use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_firebase_core::{
    EventHub, FirebaseError, FirebaseHost, HostListener, Subscription, default_host,
    host::HostCallFuture, set_default_host, wire_gen::events,
};
use serde_json::{Value as JsonValue, json};

thread_local! {
    static HUBS: [EventHub; 2] = [EventHub::new(), EventHub::new()];
}

struct Module(usize);

impl FirebaseHost for Module {
    fn call(&self, _name: &str, _args: JsonValue) -> HostCallFuture {
        Box::pin(std::future::ready(Ok(JsonValue::Null)))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        HUBS.with(|hubs| hubs[self.0].on(event, listener))
    }
}

fn press(hub: usize, id: &str) {
    HUBS.with(|hubs| hubs[hub].dispatch(events::MESSAGING_PRESS, json!({ "id": id })));
}

#[test]
fn a_listener_hears_a_module_given_late_and_the_one_that_replaces_it() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&heard);
    let subscription = default_host().on(
        events::MESSAGING_PRESS,
        Rc::new(move |payload| {
            let id = payload["id"].as_str().unwrap_or_default().to_owned();
            sink.borrow_mut().push(id);
        }),
    );
    set_default_host(Some(Arc::new(Module(0))));
    press(0, "late");
    set_default_host(Some(Arc::new(Module(1))));
    press(0, "replaced");
    press(1, "second");
    drop(subscription);
    press(1, "after");
    assert_eq!(*heard.borrow(), ["late", "second"]);
}
