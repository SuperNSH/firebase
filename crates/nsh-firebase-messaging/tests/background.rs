use std::{cell::Cell, rc::Rc, sync::Arc};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_core::{FirebaseError, FirebaseHost, host::HostCallFuture, lock};
use nsh_firebase_messaging::{BackgroundResult, Messaging};
use nsh_testing::Headless;
use serde_json::{Value, json};

static CALLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

struct Native;

impl FirebaseHost for Native {
    fn call(&self, name: &str, args: Value) -> HostCallFuture {
        lock(&CALLS).push(format!("{name} {args}"));
        Box::pin(std::future::ready(Ok(json!({}))))
    }

    fn post(&self, _name: &str, _args: Value) -> Result<(), FirebaseError> {
        Ok(())
    }
}

#[component]
fn BackgroundApp() -> impl IntoElement {
    let line = signal("idle".to_owned());
    let results = Rc::new(Cell::new(BackgroundResult::NoData));
    view()
        .flex_1()
        .child(
            view()
                .test_id("receive")
                .on_press(move || {
                    let messaging = Messaging::new(Arc::new(Native));
                    let results = Rc::clone(&results);
                    messaging.set_background_message_handler(move |message| {
                        let result = results.replace(BackgroundResult::Failed);
                        async move {
                            assert_eq!(message.message_id.as_deref(), Some("messageId"));
                            result
                        }
                    });
                    let payload = json!({
                        "id": "id-1",
                        "message": { "messageId": "messageId", "data": {}, "notification": null },
                    });
                    messaging.dispatch("firebase.messaging.backgroundMessage", &payload);
                })
                .child(text("receive")),
        )
        .child(
            view()
                .test_id("show")
                .on_press(move || line.set(lock(&CALLS).join(" ")))
                .child(text("show")),
        )
        .child(text(move || line.get()))
}

#[test]
fn a_background_message_is_reported_done_once_its_handler_ends() {
    let mut app = Headless::start(EngineConfig::new(Root::of::<BackgroundApp>())).unwrap();
    app.wait_for("id:receive").unwrap();
    app.press("id:receive").unwrap();
    app.press("id:show").unwrap();
    app.wait_for(r#"text:firebase.messaging.backgroundDone {"id":"id-1","result":"noData"}"#)
        .unwrap();
}
