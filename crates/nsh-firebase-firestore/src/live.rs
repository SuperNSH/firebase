use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::{Rc, Weak},
};

use nsh_core::element::engine_id;
use nsh_firebase_core::{FirebaseError, Subscription};
use serde_json::{Value as JsonValue, json};
use tokio::sync::oneshot;

use crate::{
    cache::Overlaid,
    channel::{ChannelHandler, ListenChannel},
    engine::{LiveEngine, Outcome, Raised},
    firestore::Firestore,
    matcher::{LiveDoc, LiveTarget},
    wire::{CANCELLED, UNAVAILABLE},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListenStats {
    pub listeners: usize,
    pub targets: usize,
    pub documents: usize,
    pub pending_writes: usize,
    pub connected: bool,
}

pub(crate) type Next = Rc<dyn Fn(Raised)>;
pub(crate) type Failed = Rc<dyn Fn(FirebaseError)>;
type SyncListener = (u64, Rc<dyn Fn()>);

struct Listening {
    target: LiveTarget,
    next: Next,
    error: Failed,
}

pub(crate) struct Live {
    me: Weak<Live>,
    firestore: Firestore,
    engine: RefCell<LiveEngine>,
    listeners: RefCell<BTreeMap<i64, Listening>>,
    in_sync: RefCell<Vec<SyncListener>>,
    outstanding: RefCell<BTreeSet<u64>>,
    waiters: RefCell<Vec<(BTreeSet<u64>, oneshot::Sender<()>)>>,
    held: RefCell<Vec<oneshot::Sender<bool>>>,
    channel: RefCell<Option<Rc<ListenChannel>>>,
    next_target: Cell<i64>,
    next_batch: Cell<u64>,
    next_sync: Cell<u64>,
    enabled: Cell<bool>,
}

thread_local! {
    static LIVES: RefCell<Vec<Rc<Live>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn live_of(firestore: &Firestore) -> Rc<Live> {
    if let Some(live) = existing_live(firestore) {
        return live;
    }
    let live = Rc::new_cyclic(|me| Live {
        me: me.clone(),
        firestore: firestore.clone(),
        engine: RefCell::new(LiveEngine::new(&firestore.database_name())),
        listeners: RefCell::new(BTreeMap::new()),
        in_sync: RefCell::new(Vec::new()),
        outstanding: RefCell::new(BTreeSet::new()),
        waiters: RefCell::new(Vec::new()),
        held: RefCell::new(Vec::new()),
        channel: RefCell::new(None),
        next_target: Cell::new(0),
        next_batch: Cell::new(0),
        next_sync: Cell::new(0),
        enabled: Cell::new(true),
    });
    LIVES.with_borrow_mut(|lives| lives.push(Rc::clone(&live)));
    live
}

pub(crate) fn existing_live(firestore: &Firestore) -> Option<Rc<Live>> {
    LIVES.with_borrow(|lives| {
        lives
            .iter()
            .find(|live| live.firestore == *firestore)
            .cloned()
    })
}

pub(crate) fn forget_live(firestore: &Firestore) -> Option<Rc<Live>> {
    LIVES.with_borrow_mut(|lives| {
        let index = lives.iter().position(|live| live.firestore == *firestore)?;
        Some(lives.remove(index))
    })
}

fn wire_target(database_name: &str, target: &LiveTarget) -> JsonValue {
    match target {
        LiveTarget::Document(path) => {
            let name = format!("{database_name}/documents/{path}");
            json!({ "documents": { "documents": [name] } })
        }
        LiveTarget::Query { parent, query, .. } => {
            let mut name = format!("{database_name}/documents");
            if !parent.is_empty() {
                name = format!("{name}/{parent}");
            }
            json!({ "query": { "parent": name, "structuredQuery": query } })
        }
    }
}

struct Handler(Weak<Live>);

impl ChannelHandler for Handler {
    fn message(&self, message: &JsonValue) {
        if let Some(live) = self.0.upgrade() {
            let outcome = live.engine.borrow_mut().watch(message);
            live.deliver(outcome);
        }
    }

    fn restarted(&self) {
        if let Some(live) = self.0.upgrade() {
            live.engine.borrow_mut().restart();
        }
    }

    fn resume_token(&self, id: i64) -> Option<String> {
        let live = self.0.upgrade()?;
        live.engine.borrow().resume_token(id)
    }
}

impl Live {
    pub(crate) fn network_enabled(&self) -> bool {
        self.enabled.get()
    }

    pub(crate) fn overlay(&self, path: &str, doc: Option<LiveDoc>) -> Overlaid {
        self.engine.borrow().overlay(path, doc)
    }

    pub(crate) fn written_paths(&self) -> Vec<String> {
        self.engine.borrow().written_paths()
    }

    pub(crate) fn listen(
        &self,
        target: LiveTarget,
        include_metadata_changes: bool,
        next: Next,
        error: Failed,
    ) -> Result<Subscription, FirebaseError> {
        self.firestore.assert_running()?;
        if engine_id().is_none() {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "a Firestore listener needs a running NSH app",
            ));
        }
        let id = self.next_target.get() + 2;
        self.next_target.set(id);
        let wire = wire_target(&self.firestore.database_name(), &target);
        let outcome = self
            .engine
            .borrow_mut()
            .listen(id, target.clone(), include_metadata_changes);
        let listening = Listening {
            target,
            next,
            error,
        };
        self.listeners.borrow_mut().insert(id, listening);
        self.deliver(outcome);
        if self.enabled.get() && self.listeners.borrow().contains_key(&id) {
            self.connect().add(id, wire);
        }
        let me = self.me.clone();
        Ok(Subscription::new(move || {
            if let Some(live) = me.upgrade() {
                live.stop(id);
            }
        }))
    }

    pub(crate) fn on_snapshots_in_sync(
        &self,
        callback: Rc<dyn Fn()>,
    ) -> Result<Subscription, FirebaseError> {
        self.firestore.assert_running()?;
        let id = self.next_sync.get() + 1;
        self.next_sync.set(id);
        self.in_sync.borrow_mut().push((id, Rc::clone(&callback)));
        callback();
        let me = self.me.clone();
        Ok(Subscription::new(move || {
            if let Some(live) = me.upgrade() {
                live.in_sync.borrow_mut().retain(|(known, _)| *known != id);
            }
        }))
    }

    pub(crate) async fn write(&self, writes: Vec<JsonValue>) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if writes.is_empty() {
            return Ok(());
        }
        let id = self.next_batch.get() + 1;
        self.next_batch.set(id);
        self.outstanding.borrow_mut().insert(id);
        let outcome = self.engine.borrow_mut().write(id, &writes);
        self.deliver(outcome);
        let queued = writes.clone();
        self.firestore
            .update_cache(|cache| cache.add_pending(id, queued.clone()));
        let result = self.commit(writes).await;
        let outcome = match &result {
            Ok(commit_time) => self
                .engine
                .borrow_mut()
                .acknowledge(id, commit_time.as_deref()),
            Err(_) => self.engine.borrow_mut().reject(id),
        };
        self.deliver(outcome);
        match &result {
            Ok(commit_time) => self.firestore.update_cache(|cache| {
                cache.remove_pending(id);
                cache.acknowledge(&queued, commit_time.as_deref());
            }),
            Err(_) if !self.firestore.is_terminated() => {
                self.firestore
                    .update_cache(|cache| cache.remove_pending(id));
            }
            Err(_) => {}
        }
        self.settle(id);
        result.map(|_| ())
    }

    async fn commit(&self, writes: Vec<JsonValue>) -> Result<Option<String>, FirebaseError> {
        if !self.enabled.get() {
            let (resume, resumed) = oneshot::channel();
            self.held.borrow_mut().push(resume);
            if resumed.await != Ok(true) {
                return Err(FirebaseError::new(
                    CANCELLED,
                    "the Firestore instance was terminated",
                ));
            }
        }
        self.firestore.commit(writes).await
    }

    fn settle(&self, id: u64) {
        self.outstanding.borrow_mut().remove(&id);
        let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
        let mut kept = Vec::new();
        for (mut ids, done) in waiters {
            ids.remove(&id);
            if ids.is_empty() {
                let _ = done.send(());
            } else {
                kept.push((ids, done));
            }
        }
        self.waiters.borrow_mut().extend(kept);
    }

    pub(crate) async fn wait_for_pending_writes(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        let ids = self.outstanding.borrow().clone();
        if ids.is_empty() {
            return Ok(());
        }
        let (done, finished) = oneshot::channel();
        self.waiters.borrow_mut().push((ids, done));
        let _ = finished.await;
        Ok(())
    }

    pub(crate) fn enable_network(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if self.enabled.replace(true) {
            return Ok(());
        }
        let outcome = self.engine.borrow_mut().set_online(true);
        self.deliver(outcome);
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for resume in held {
            let _ = resume.send(true);
        }
        let targets: Vec<(i64, LiveTarget)> = self
            .listeners
            .borrow()
            .iter()
            .map(|(id, listening)| (*id, listening.target.clone()))
            .collect();
        if !targets.is_empty() {
            let channel = self.connect();
            let database_name = self.firestore.database_name();
            for (id, target) in targets {
                channel.add(id, wire_target(&database_name, &target));
            }
        }
        Ok(())
    }

    pub(crate) fn disable_network(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if !self.enabled.replace(false) {
            return Ok(());
        }
        self.disconnect();
        let outcome = self.engine.borrow_mut().set_online(false);
        self.deliver(outcome);
        Ok(())
    }

    pub(crate) fn terminate(&self) {
        self.disconnect();
        let listeners = std::mem::take(&mut *self.listeners.borrow_mut());
        drop(listeners);
        self.in_sync.borrow_mut().clear();
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for resume in held {
            let _ = resume.send(false);
        }
    }

    pub(crate) fn stats(&self) -> ListenStats {
        let sizes = self.engine.borrow().sizes();
        ListenStats {
            listeners: self.listeners.borrow().len(),
            targets: sizes.targets,
            documents: sizes.documents,
            pending_writes: self.outstanding.borrow().len(),
            connected: self.channel.borrow().is_some(),
        }
    }

    fn stop(&self, id: i64) {
        if self.listeners.borrow_mut().remove(&id).is_none() {
            return;
        }
        self.engine.borrow_mut().unlisten(id);
        if let Some(channel) = self.current_channel() {
            channel.remove(id);
        }
        if self.listeners.borrow().is_empty() {
            self.disconnect();
        }
    }

    fn current_channel(&self) -> Option<Rc<ListenChannel>> {
        self.channel.borrow().clone()
    }

    fn connect(&self) -> Rc<ListenChannel> {
        if let Some(channel) = self.current_channel() {
            return channel;
        }
        let handler = Box::new(Handler(self.me.clone()));
        let channel = ListenChannel::open(self.firestore.clone(), handler);
        *self.channel.borrow_mut() = Some(Rc::clone(&channel));
        channel
    }

    fn disconnect(&self) {
        let channel = self.channel.borrow_mut().take();
        if let Some(channel) = channel {
            channel.close();
        }
    }

    fn remember(&self, target: &LiveTarget, raised: &Raised) {
        if raised.from_cache {
            return;
        }
        self.firestore.update_cache(|cache| {
            for view in raised.docs.iter().filter(|view| !view.pending) {
                cache.remember(&view.doc.path, Some(view.doc.clone()));
            }
            if let LiveTarget::Document(path) = target
                && raised.docs.is_empty()
                && !raised.has_pending_writes
            {
                cache.remember(path, None);
            }
        });
    }

    fn deliver(&self, outcome: Outcome) {
        let raised_any = !outcome.raised.is_empty();
        for raised in outcome.raised {
            let found = self
                .listeners
                .borrow()
                .get(&raised.id)
                .map(|listening| (Rc::clone(&listening.next), listening.target.clone()));
            if let Some((next, target)) = found {
                self.remember(&target, &raised);
                next(raised);
            }
        }
        let failed = !outcome.errors.is_empty();
        for failure in outcome.errors {
            let listening = self.listeners.borrow_mut().remove(&failure.id);
            if let Some(channel) = self.current_channel() {
                channel.forget(failure.id);
            }
            if let Some(listening) = listening {
                (listening.error)(FirebaseError::new(&failure.code, failure.message));
            }
        }
        if failed && self.listeners.borrow().is_empty() {
            self.disconnect();
        }
        for id in outcome.relisten {
            if let Some(channel) = self.current_channel() {
                channel.relisten(id);
            }
        }
        if raised_any {
            let callbacks: Vec<Rc<dyn Fn()>> = self
                .in_sync
                .borrow()
                .iter()
                .map(|(_, callback)| Rc::clone(callback))
                .collect();
            for callback in callbacks {
                callback();
            }
        }
    }
}
