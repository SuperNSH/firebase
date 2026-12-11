use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use nsh_core::prelude::{spawn, try_os};
use serde_json::Value as JsonValue;

use crate::{host::HostListener, subscription::Subscription, wire_gen::EVENT_QUEUE_LIMIT};

#[derive(Clone, Default)]
pub struct EventHub(Rc<RefCell<HubState>>);

#[derive(Default)]
struct HubState {
    listeners: Vec<(u64, String, HostListener)>,
    queue: VecDeque<(String, JsonValue)>,
    next_id: u64,
}

impl EventHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on(&self, event: &str, listener: HostListener) -> Subscription {
        let id = {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.listeners.push((id, event.to_owned(), listener));
            id
        };
        if try_os().is_some() {
            let hub = self.clone();
            let event = event.to_owned();
            spawn(async move { hub.replay(&event) });
        } else {
            self.replay(event);
        }
        let state = Rc::downgrade(&self.0);
        Subscription::new(move || {
            if let Some(state) = state.upgrade() {
                state
                    .borrow_mut()
                    .listeners
                    .retain(|(known, _, _)| *known != id);
            }
        })
    }

    pub fn dispatch(&self, event: &str, payload: JsonValue) {
        if self.listeners(event).is_empty() {
            let mut state = self.0.borrow_mut();
            state.queue.push_back((event.to_owned(), payload));
            if state.queue.len() > EVENT_QUEUE_LIMIT {
                state.queue.pop_front();
            }
            return;
        }
        self.replay(event);
        self.deliver(event, &payload);
    }

    fn replay(&self, event: &str) {
        while !self.listeners(event).is_empty() {
            let queued = {
                let mut state = self.0.borrow_mut();
                let index = state.queue.iter().position(|(name, _)| name == event);
                index.and_then(|index| state.queue.remove(index))
            };
            let Some((_, payload)) = queued else { return };
            self.deliver(event, &payload);
        }
    }

    fn deliver(&self, event: &str, payload: &JsonValue) {
        for listener in self.listeners(event) {
            listener(payload);
        }
    }

    fn listeners(&self, event: &str) -> Vec<HostListener> {
        self.0
            .borrow()
            .listeners
            .iter()
            .filter(|(_, name, _)| name == event)
            .map(|(_, _, listener)| Rc::clone(listener))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorder() -> (Rc<RefCell<Vec<u64>>>, HostListener) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let listener: HostListener =
            Rc::new(move |payload| sink.borrow_mut().push(payload.as_u64().unwrap()));
        (seen, listener)
    }

    #[test]
    fn the_newest_hundred_events_wait_for_a_listener_and_replay_once() {
        let hub = EventHub::new();
        for n in 0..105_u64 {
            hub.dispatch("a", n.into());
        }
        let (seen, listener) = recorder();
        let first = hub.on("a", listener);
        assert_eq!(*seen.borrow(), (5..105).collect::<Vec<_>>());
        drop(first);
        let (again, listener) = recorder();
        let _second = hub.on("a", listener);
        assert!(again.borrow().is_empty());
    }

    #[test]
    fn a_dropped_subscription_hears_nothing_more() {
        let hub = EventHub::new();
        let (seen, listener) = recorder();
        let subscription = hub.on("a", listener);
        hub.dispatch("a", 1.into());
        drop(subscription);
        hub.dispatch("a", 2.into());
        assert_eq!(*seen.borrow(), vec![1]);
    }
}
