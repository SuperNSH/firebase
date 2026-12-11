use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use nsh_firebase_core::error::{ACCESS_DENIED, FirebaseError, HOST_ERROR};
use nsh_firebase_core::host::{
    FirebaseHost, HostCallFuture, HostChannel, HostListener, NativeHost, PureHost,
};
use nsh_firebase_core::subscription::Subscription;
use nsh_firebase_installations::{Installations, KeyValueStore, MemoryStore, get_installations};
use serde_json::{Value as JsonValue, json};

struct StubChannel {
    calls: Mutex<Vec<(String, JsonValue)>>,
    answers: HashMap<String, Answer>,
}

#[derive(Clone)]
enum Answer {
    Value(JsonValue),
    Error(String, String),
}

impl HostChannel for StubChannel {
    fn call(
        &self,
        name: String,
        args: JsonValue,
    ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + Send>> {
        self.calls
            .lock()
            .expect("call log")
            .push((name.clone(), args));
        let answer = self.answers.get(&name).cloned();
        Box::pin(async move {
            match answer {
                Some(Answer::Value(value)) => Ok(value),
                Some(Answer::Error(code, message)) => {
                    Err(FirebaseError::from_host_code(&code, message))
                }
                None => Ok(JsonValue::Null),
            }
        })
    }

    fn post(&self, _name: String, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }
}

fn stub(answers: &[(String, Answer)]) -> (Installations, Arc<StubChannel>) {
    let channel = Arc::new(StubChannel {
        calls: Mutex::new(Vec::new()),
        answers: answers.iter().cloned().collect(),
    });
    let host: Arc<dyn FirebaseHost> = Arc::new(NativeHost::new(channel.clone()));
    (installations(host), channel)
}

fn installations(host: Arc<dyn FirebaseHost>) -> Installations {
    let app = nsh_firebase_core::initialize_app(
        nsh_firebase_core::FirebaseOptions::demo(),
        "installations-native-test",
    )
    .unwrap();
    let store: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
    Installations::new(app, store, host)
}

fn answered(name: &str, reply: JsonValue) -> (String, Answer) {
    (name.to_owned(), Answer::Value(reply))
}

fn rejected(name: &str, native_code: &str, message: &str) -> (String, Answer) {
    (
        name.to_owned(),
        Answer::Error(native_code.to_owned(), message.to_owned()),
    )
}

fn calls(channel: &StubChannel) -> Vec<(String, JsonValue)> {
    channel.calls.lock().expect("call log").clone()
}

#[tokio::test]
async fn get_id_routes_through_the_host_and_reads_the_id() {
    let (installations, channel) = stub(&[answered(
        "firebase.installations.getId",
        json!({ "id": "native-fid-1" }),
    )]);
    assert_eq!(installations.get_id().await.unwrap(), "native-fid-1");
    assert_eq!(installations.id(), None);
    assert_eq!(
        calls(&channel),
        vec![(
            "firebase.installations.getId".to_owned(),
            json!({ "app": "installations-native-test" })
        )]
    );
}

#[tokio::test]
async fn get_token_routes_through_the_host_and_reads_the_token() {
    let (installations, channel) = stub(&[answered(
        "firebase.installations.getToken",
        json!({ "token": "native-token-1" }),
    )]);
    assert_eq!(
        installations.get_token(true).await.unwrap(),
        "native-token-1"
    );
    assert_eq!(
        calls(&channel),
        vec![(
            "firebase.installations.getToken".to_owned(),
            json!({ "app": "installations-native-test", "forceRefresh": true })
        )]
    );
}

#[tokio::test]
async fn a_reply_without_the_field_is_a_host_error() {
    let (installations, channel) = stub(&[
        answered("firebase.installations.getId", json!({ "nope": 1 })),
        answered("firebase.installations.getToken", json!({ "token": "" })),
    ]);
    let error = installations.get_id().await.unwrap_err();
    assert_eq!(error.code, HOST_ERROR);
    assert!(
        error
            .message
            .contains("`firebase.installations.getId` answered without an id"),
        "{error}"
    );
    let error = installations.get_token(false).await.unwrap_err();
    assert_eq!(error.code, HOST_ERROR);
    assert!(
        error
            .message
            .contains("`firebase.installations.getToken` answered without a token"),
        "{error}"
    );
    assert_eq!(calls(&channel).len(), 2);
}

#[tokio::test]
async fn a_failed_registration_keeps_the_host_error() {
    let (installations, _channel) = stub(&[rejected(
        "firebase.installations.getId",
        "ERR_NSH_HOST_ERROR",
        "FIS registration failed: fake project rejected",
    )]);
    let error = installations.get_id().await.unwrap_err();
    assert_eq!(error.code, HOST_ERROR);
    assert_eq!(error.native_code.as_deref(), Some("ERR_NSH_HOST_ERROR"));
    assert!(error.message.contains("fake project rejected"), "{error}");
}

#[tokio::test]
async fn a_refused_host_name_stays_a_denial() {
    let (installations, _channel) = stub(&[rejected(
        "firebase.installations.getToken",
        "ERR_ACCESS_DENIED",
        "`firebase.installations.getToken` is not granted",
    )]);
    let error = installations.get_token(false).await.unwrap_err();
    assert_eq!(error.code, ACCESS_DENIED);
    assert_eq!(error.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
}

#[tokio::test]
async fn delete_routes_through_the_host() {
    let (installations, channel) = stub(&[answered("firebase.installations.delete", json!({}))]);
    installations.delete().await.unwrap();
    assert_eq!(
        calls(&channel),
        vec![(
            "firebase.installations.delete".to_owned(),
            json!({ "app": "installations-native-test" })
        )]
    );
}

#[test]
fn one_app_has_one_installations_until_it_is_deleted() {
    let options = nsh_firebase_core::FirebaseOptions::demo();
    let app = nsh_firebase_core::initialize_app(options.clone(), "installations-cached").unwrap();
    let first = get_installations(&app);
    assert!(Arc::ptr_eq(&first, &get_installations(&app)));
    nsh_firebase_core::delete_app(&app);
    let again = nsh_firebase_core::initialize_app(options, "installations-cached").unwrap();
    assert!(!Arc::ptr_eq(&first, &get_installations(&again)));
}

#[derive(Default)]
struct EventHost(RefCell<Vec<HostListener>>);

thread_local! {
    static EVENTS: EventHost = EventHost::default();
}

struct Emitter;

impl FirebaseHost for Emitter {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        PureHost.call(name, args)
    }

    fn post(&self, name: &str, args: JsonValue) -> Result<(), FirebaseError> {
        PureHost.post(name, args)
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        assert_eq!(event, "firebase.installations.idChanged");
        EVENTS.with(|events| events.0.borrow_mut().push(listener));
        Subscription::new(|| EVENTS.with(|events| events.0.borrow_mut().clear()))
    }
}

fn emit(payload: JsonValue) {
    let listeners = EVENTS.with(|events| events.0.borrow().clone());
    for listener in listeners {
        listener(&payload);
    }
}

#[test]
fn the_native_id_change_reaches_its_own_app_until_the_listener_leaves() {
    let installations = installations(Arc::new(Emitter));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&heard);
    let listening = installations.on_id_change(move |id| sink.borrow_mut().push(id.to_owned()));
    emit(json!({ "app": "installations-native-test", "id": "fid-1" }));
    emit(json!({ "app": "another", "id": "fid-2" }));
    emit(json!({ "app": "installations-native-test" }));
    drop(listening);
    emit(json!({ "app": "installations-native-test", "id": "fid-3" }));
    assert_eq!(*heard.borrow(), ["fid-1"]);
}
