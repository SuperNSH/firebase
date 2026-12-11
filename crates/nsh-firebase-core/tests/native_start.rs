use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, default_host, delete_app, get_apps,
    host::HostCallFuture, initialize_app, lock, set_default_host,
};
use nsh_testing::Headless;
use serde_json::{Value as JsonValue, json};
use tokio::sync::Semaphore;

static TURN: Mutex<()> = Mutex::new(());
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

static GATED: AtomicBool = AtomicBool::new(false);
static GATE: Semaphore = Semaphore::const_new(0);

struct Module;

impl FirebaseHost for Module {
    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        lock(&ASKED).push(name.to_owned());
        if !GATED.load(Ordering::SeqCst) {
            return Box::pin(std::future::ready(Ok(json!({ "configured": true }))));
        }
        Box::pin(async {
            if let Ok(permit) = GATE.acquire().await {
                permit.forget();
            }
            lock(&ASKED).push("answered".to_owned());
            Ok(json!({ "configured": true }))
        })
    }

    fn post(&self, name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        lock(&ASKED).push(name.to_owned());
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            products: vec!["crashlytics".to_owned()],
            ..Capabilities::default()
        })
    }
}

fn asked() -> String {
    lock(&ASKED).join(" ")
}

#[component]
fn StartApp() -> impl IntoElement {
    let line = signal("idle".to_owned());
    let calling = Rc::new(RefCell::new(None));
    let called = Rc::clone(&calling);
    view()
        .flex_1()
        .child(
            view()
                .test_id("initialize")
                .on_press(move || {
                    let app = initialize_app(FirebaseOptions::demo(), "[DEFAULT]");
                    line.set(app.map_or_else(|error| error.code, |_| "initialized".to_owned()));
                })
                .child(text("initialize")),
        )
        .child(
            view()
                .test_id("log")
                .on_press(move || {
                    let sent = default_host().post("firebase.crashlytics.log", json!({}));
                    line.set(sent.map_or_else(|error| error.code, |()| "sent".to_owned()));
                })
                .child(text("log")),
        )
        .child(
            view()
                .test_id("call")
                .on_press(move || {
                    let call = default_host().call("firebase.crashlytics.crash", json!({}));
                    calling.replace(Some(spawn(call)));
                    line.set("calling".to_owned());
                })
                .child(text("call")),
        )
        .child(
            view()
                .test_id("cancel")
                .on_press(move || {
                    if let Some(call) = called.take() {
                        call.cancel();
                    }
                    line.set("cancelled".to_owned());
                })
                .child(text("cancel")),
        )
        .child(
            view()
                .test_id("show")
                .on_press(move || line.set(asked()))
                .child(text("show")),
        )
        .child(text(move || line.get()))
}

fn start() -> (MutexGuard<'static, ()>, Headless) {
    start_with(|| {})
}

fn start_with(set_up: impl FnOnce()) -> (MutexGuard<'static, ()>, Headless) {
    let turn = lock(&TURN);
    for app in get_apps() {
        delete_app(&app);
    }
    lock(&ASKED).clear();
    GATED.store(false, Ordering::SeqCst);
    set_default_host(Some(Arc::new(Module)));
    set_up();
    let mut config = EngineConfig::new(Root::of::<StartApp>());
    config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:show").unwrap();
    (turn, app)
}

#[test]
fn an_app_is_configured_before_any_product_is_used() {
    let (_turn, mut app) = start();
    app.press("id:initialize").unwrap();
    app.wait_for("text:initialized").unwrap();
    app.press("id:show").unwrap();
    app.wait_for("text:firebase.core.configure").unwrap();
}

#[test]
fn a_first_post_waits_for_the_configuration() {
    let (_turn, mut app) = start();
    app.press("id:initialize").unwrap();
    app.press("id:log").unwrap();
    app.wait_for("text:sent").unwrap();
    app.press("id:show").unwrap();
    app.wait_for("text:firebase.core.configure firebase.crashlytics.log")
        .unwrap();
}

#[test]
fn a_module_that_never_answers_configure_holds_a_post_for_thirty_seconds() {
    let (_turn, mut app) = start();
    GATED.store(true, Ordering::SeqCst);
    app.press("id:initialize").unwrap();
    app.press("id:log").unwrap();
    app.wait_for("text:sent").unwrap();
    app.run_for(Duration::from_secs(31)).unwrap();
    app.press("id:show").unwrap();
    app.wait_for("text:firebase.core.configure firebase.crashlytics.log")
        .unwrap();
}

#[test]
fn a_cancelled_call_never_cancels_the_configuration() {
    let (_turn, mut app) = start_with(|| {
        initialize_app(FirebaseOptions::demo(), "[DEFAULT]").unwrap();
    });
    GATED.store(true, Ordering::SeqCst);
    app.press("id:call").unwrap();
    app.wait_for("text:calling").unwrap();
    app.press("id:cancel").unwrap();
    app.wait_for("text:cancelled").unwrap();
    GATE.add_permits(1);
    app.press("id:log").unwrap();
    app.wait_for("text:sent").unwrap();
    app.run_for(Duration::from_secs(1)).unwrap();
    app.press("id:show").unwrap();
    app.wait_for("text:firebase.core.configure answered firebase.crashlytics.log")
        .unwrap();
}
