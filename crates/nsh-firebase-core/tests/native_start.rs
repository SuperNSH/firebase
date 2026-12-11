use std::sync::{Arc, Mutex, MutexGuard};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, default_host, delete_app, get_apps,
    host::HostCallFuture, initialize_app, lock, set_default_host,
};
use nsh_testing::Headless;
use serde_json::{Value as JsonValue, json};

static TURN: Mutex<()> = Mutex::new(());
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Module;

impl FirebaseHost for Module {
    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        lock(&ASKED).push(name.to_owned());
        Box::pin(std::future::ready(Ok(json!({ "configured": true }))))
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

fn first_and_last() -> String {
    let asked = lock(&ASKED);
    let first = asked.first().map_or("none", String::as_str);
    let last = asked.last().map_or("none", String::as_str);
    format!("{first} {last}")
}

#[component]
fn StartApp() -> impl IntoElement {
    let line = signal("idle".to_owned());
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
                .test_id("show")
                .on_press(move || line.set(first_and_last()))
                .child(text("show")),
        )
        .child(text(move || line.get()))
}

fn start() -> (MutexGuard<'static, ()>, Headless) {
    let turn = lock(&TURN);
    for app in get_apps() {
        delete_app(&app);
    }
    lock(&ASKED).clear();
    set_default_host(Some(Arc::new(Module)));
    let mut app = Headless::start(EngineConfig::new(Root::of::<StartApp>())).unwrap();
    app.wait_for("id:show").unwrap();
    (turn, app)
}

#[test]
fn an_app_is_configured_before_any_product_is_used() {
    let (_turn, mut app) = start();
    app.press("id:initialize").unwrap();
    app.wait_for("text:initialized").unwrap();
    app.press("id:show").unwrap();
    app.wait_for("text:firebase.core.configure firebase.core.configure")
        .unwrap();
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
