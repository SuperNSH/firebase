use std::sync::Arc;

use nsh_firebase_core::{
    Capabilities, EventHub, FirebaseError, FirebaseHost, HostListener, Subscription,
    host::HostCallFuture,
};
use serde_json::Value;

use crate::vectors::{Fake, folder, read};

thread_local! {
    static HUB: EventHub = EventHub::new();
}

pub struct Listening(pub Arc<Fake>);

pub fn emit(event: &str, payload: Value) {
    HUB.with(|hub| hub.dispatch(event, payload));
}

pub fn payloads(product: &str, event: &str) -> Vec<Value> {
    let vector = read(&folder(product).join(format!("event.{event}.json")));
    vector["payloads"].as_array().unwrap().clone()
}

impl FirebaseHost for Listening {
    fn call(&self, name: &str, args: Value) -> HostCallFuture {
        self.0.call(name, args)
    }

    fn post(&self, name: &str, args: Value) -> Result<(), FirebaseError> {
        self.0.post(name, args)
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        HUB.with(|hub| hub.on(event, listener))
    }

    fn capabilities(&self) -> Option<Capabilities> {
        self.0.capabilities()
    }
}
