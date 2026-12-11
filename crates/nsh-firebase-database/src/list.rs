use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::{Rc, Weak};

use nsh_firebase_core::{FirebaseError, Subscription};

use crate::modular::{
    ListenerOptions, Query, on_child_added, on_child_changed, on_child_moved, on_child_removed,
    on_value,
};
use crate::snapshot::DataSnapshot;

type ValueCallback = Box<dyn Fn(&DataSnapshot)>;
type ChildCallback = Box<dyn Fn(usize, &DataSnapshot)>;
type MovedCallback = Box<dyn Fn(usize, usize, &DataSnapshot)>;
type Comparator = Box<dyn Fn(&DataSnapshot, &DataSnapshot) -> Ordering>;

#[derive(Default)]
pub struct FirebaseListOptions {
    pub on_child_added: Option<ChildCallback>,
    pub on_child_removed: Option<ChildCallback>,
    pub on_child_changed: Option<ChildCallback>,
    pub on_child_moved: Option<MovedCallback>,
    pub on_value: Option<ValueCallback>,
    pub on_error: Option<Box<dyn Fn(FirebaseError)>>,
}

struct State {
    options: FirebaseListOptions,
    comparator: Option<Comparator>,
    items: RefCell<Vec<DataSnapshot>>,
    failed: Cell<bool>,
}

fn tell(callback: &Option<ChildCallback>, index: usize, snapshot: &DataSnapshot) {
    if let Some(callback) = callback {
        callback(index, snapshot);
    }
}

impl State {
    fn position(&self, key: Option<&str>) -> Option<usize> {
        self.items
            .borrow()
            .iter()
            .position(|item| item.key().as_deref() == key)
    }

    fn after(&self, previous: Option<&str>) -> usize {
        previous
            .and_then(|key| self.position(Some(key)))
            .map_or(0, |index| index + 1)
    }

    fn sort(&self) {
        if let Some(comparator) = &self.comparator {
            let mut items = self.items.take();
            items.sort_by(|a, b| comparator(a, b));
            self.items.replace(items);
        }
    }

    fn remove(&self, snapshot: &DataSnapshot) -> Option<usize> {
        let index = self.position(snapshot.key().as_deref())?;
        self.items.borrow_mut().remove(index);
        Some(index)
    }

    fn added(&self, snapshot: &DataSnapshot, previous: Option<&str>) {
        let place = self.after(previous);
        self.items.borrow_mut().insert(place, snapshot.clone());
        self.sort();
        let index = self.position(snapshot.key().as_deref()).unwrap_or(place);
        tell(&self.options.on_child_added, index, snapshot);
    }

    fn removed(&self, snapshot: &DataSnapshot) {
        if let Some(index) = self.remove(snapshot) {
            tell(&self.options.on_child_removed, index, snapshot);
        }
    }

    fn changed(&self, snapshot: &DataSnapshot) {
        let Some(place) = self.position(snapshot.key().as_deref()) else {
            return;
        };
        self.items.borrow_mut()[place] = snapshot.clone();
        self.sort();
        let index = self.position(snapshot.key().as_deref()).unwrap_or(place);
        tell(&self.options.on_child_changed, index, snapshot);
    }

    fn moved(&self, snapshot: &DataSnapshot, previous: Option<&str>) {
        if self.comparator.is_some() {
            return;
        }
        let Some(from) = self.remove(snapshot) else {
            return;
        };
        let to = self.after(previous);
        self.items.borrow_mut().insert(to, snapshot.clone());
        if let Some(callback) = &self.options.on_child_moved {
            callback(from, to, snapshot);
        }
    }

    fn fail(&self, error: FirebaseError) {
        if !self.failed.replace(true)
            && let Some(callback) = &self.options.on_error
        {
            callback(error);
        }
    }
}

struct LiveList {
    state: Rc<State>,
    subscriptions: RefCell<Vec<Subscription>>,
}

impl LiveList {
    fn new(
        query: &Query,
        options: FirebaseListOptions,
        comparator: Option<Comparator>,
    ) -> Result<Self, FirebaseError> {
        let state = Rc::new(State {
            options,
            comparator,
            items: RefCell::default(),
            failed: Cell::new(false),
        });
        let with = |act: fn(&State, &DataSnapshot, Option<&str>)| {
            let state: Weak<State> = Rc::downgrade(&state);
            move |snapshot: DataSnapshot, previous: Option<String>| {
                if let Some(state) = state.upgrade() {
                    act(&state, &snapshot, previous.as_deref());
                }
            }
        };
        let cancelled = || {
            let state = Rc::downgrade(&state);
            ListenerOptions::default().on_cancel(move |error| {
                if let Some(state) = state.upgrade() {
                    state.fail(error);
                }
            })
        };
        let removed = with(|state, snapshot, _| state.removed(snapshot));
        let value = with(|state, snapshot, _| {
            if let Some(callback) = &state.options.on_value {
                callback(snapshot);
            }
        });
        let subscriptions = vec![
            on_child_added(query, with(State::added), cancelled())?,
            on_child_removed(query, move |snapshot| removed(snapshot, None), cancelled())?,
            on_child_moved(query, with(State::moved), cancelled())?,
            on_child_changed(
                query,
                with(|state, snapshot, _| state.changed(snapshot)),
                cancelled(),
            )?,
            on_value(query, move |snapshot| value(snapshot, None), cancelled())?,
        ];
        Ok(Self {
            state,
            subscriptions: RefCell::new(subscriptions),
        })
    }
}

pub struct FirebaseList(LiveList);

impl FirebaseList {
    pub fn new(query: &Query, options: FirebaseListOptions) -> Result<Self, FirebaseError> {
        LiveList::new(query, options, None).map(Self)
    }

    pub fn snapshots(&self) -> Vec<DataSnapshot> {
        self.0.state.items.borrow().clone()
    }

    pub fn clear(&self) {
        self.0.subscriptions.take();
    }
}

pub struct FirebaseSortedList(LiveList);

impl FirebaseSortedList {
    pub fn new(
        query: &Query,
        comparator: impl Fn(&DataSnapshot, &DataSnapshot) -> Ordering + 'static,
        options: FirebaseListOptions,
    ) -> Result<Self, FirebaseError> {
        LiveList::new(query, options, Some(Box::new(comparator))).map(Self)
    }

    pub fn snapshots(&self) -> Vec<DataSnapshot> {
        self.0.state.items.borrow().clone()
    }

    pub fn clear(&self) {
        self.0.subscriptions.take();
    }
}
