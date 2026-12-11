use std::{
    future::{Future, pending, ready},
    pin::pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::future::select;
use nsh_firebase_auth::{KeyValueStore, native};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, host::HostCallFuture, lock, set_default_host,
    wire_gen::AuthOpenSessionArgs,
};
use serde_json::{Value as JsonValue, json};

const BRIEFLY: Duration = Duration::from_millis(50);

static TURN: Mutex<()> = Mutex::new(());

enum Answer {
    Never,
    Value(JsonValue),
    Refused(&'static str),
}

struct Host(fn(&str) -> Answer);

impl FirebaseHost for Host {
    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        let reply: Result<JsonValue, FirebaseError> = match (self.0)(name) {
            Answer::Never => return Box::pin(pending::<Result<JsonValue, FirebaseError>>()),
            Answer::Value(value) => Ok(value),
            Answer::Refused(code) => Err(FirebaseError::new(code, "refused")),
        };
        Box::pin(ready(reply))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            features: vec!["session".to_owned(), "secure-store".to_owned()],
            configured: true,
            ..Capabilities::default()
        })
    }
}

fn run<F: Future>(work: F) -> F::Output {
    let _turn = lock(&TURN);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let output = runtime.block_on(work);
    set_default_host(None);
    output
}

fn hosted(answer: fn(&str) -> Answer) {
    set_default_host(Some(Arc::new(Host(answer)) as Arc<dyn FirebaseHost>));
}

fn session() -> AuthOpenSessionArgs {
    AuthOpenSessionArgs {
        url: "https://accounts.example.test/authorize?state=fake".to_owned(),
        callback_scheme: "dev.nsh.demo".to_owned(),
        ephemeral: None,
    }
}

fn code<T>(answer: Result<T, FirebaseError>) -> String {
    answer.err().map(|error| error.code).unwrap_or_default()
}

#[test]
fn a_session_waits_five_minutes_by_default() {
    assert_eq!(native::SESSION_DEADLINE, Duration::from_millis(300_000));
}

#[test]
fn a_session_past_its_deadline_times_out() {
    run(async {
        hosted(|_| Answer::Never);
        let answer = native::open_session_within(&session(), BRIEFLY).await;
        assert_eq!(code(answer), "core/timeout");
    });
}

#[test]
fn a_new_session_cancels_the_one_before() {
    run(async {
        hosted(|_| Answer::Never);
        let args = session();
        let later = async {
            tokio::task::yield_now().await;
            native::open_session_within(&args, BRIEFLY).await
        };
        let (first, second) = tokio::join!(native::open_session(&args), later);
        assert_eq!(code(first), "core/cancelled");
        assert_eq!(code(second), "core/timeout");
    });
}

#[test]
fn a_dropped_session_leaves_the_next_one_alone() {
    run(async {
        hosted(|_| Answer::Never);
        let args = session();
        let first = pin!(native::open_session(&args));
        drop(select(first, pin!(ready(()))).await);
        hosted(|_| Answer::Value(json!({ "url": "dev.nsh.demo://done?code=fake" })));
        let answer = native::open_session_within(&args, BRIEFLY).await;
        assert_eq!(answer.unwrap().url, "dev.nsh.demo://done?code=fake");
    });
}

#[test]
fn a_machine_without_a_keyring_keeps_the_session_in_memory() {
    run(async {
        hosted(|_| Answer::Refused("core/unavailable"));
        let store = native::SecureStore::load("[DEFAULT]").await;
        assert!(store.is_memory_only());
        assert_eq!(store.get("nsh.firebase.auth.[DEFAULT]"), None);
        store.set("nsh.firebase.auth.[DEFAULT]", "fake-session".to_owned());
        assert_eq!(
            store.get("nsh.firebase.auth.[DEFAULT]").as_deref(),
            Some("fake-session")
        );
        store.remove("nsh.firebase.auth.[DEFAULT]");
        assert_eq!(store.get("nsh.firebase.auth.[DEFAULT]"), None);
    });
}

#[test]
fn a_stored_session_is_read_back_from_the_keyring() {
    run(async {
        hosted(|_| Answer::Value(json!({ "value": "fake-session" })));
        let store = native::SecureStore::load("[DEFAULT]").await;
        assert!(!store.is_memory_only());
        assert_eq!(
            store.get("nsh.firebase.auth.[DEFAULT]").as_deref(),
            Some("fake-session")
        );
    });
}

#[test]
fn a_failing_keyring_is_not_mistaken_for_a_missing_one() {
    run(async {
        hosted(|_| Answer::Refused("core/host-error"));
        let store = native::SecureStore::load("[DEFAULT]").await;
        assert!(!store.is_memory_only());
    });
}
