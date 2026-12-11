#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, SystemTime},
};

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_app_check::{
    AppCheck, AppCheckProvider, CustomProvider, CustomToken, initialize_app_check,
};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, Subscription, initialize_app};
use nsh_testing::Headless;

const MINUTE: Duration = Duration::from_secs(60);

fn provider(failing: u32) -> AppCheckProvider {
    let calls = Rc::new(Cell::new(0));
    AppCheckProvider::Custom(CustomProvider::new(move |_| {
        calls.set(calls.get() + 1);
        let call = calls.get();
        async move {
            if call > 1 && call <= 1 + failing {
                return Err(FirebaseError::new("app-check/token-error", "offline"));
            }
            Ok(CustomToken {
                token: format!("token-{call}"),
                expire_time_millis: nsh_core::time::unix_ms() as u64 + 3_600_000,
            })
        }
    }))
}

fn hanging() -> AppCheckProvider {
    AppCheckProvider::Custom(CustomProvider::new(|_| std::future::pending()))
}

#[component]
fn RefreshApp() -> impl IntoElement {
    let line = signal("idle".to_owned());
    let held: Rc<RefCell<Option<(AppCheck, Subscription)>>> = Rc::default();
    let stopping = Rc::clone(&held);
    let start = move |name: &'static str, provider: AppCheckProvider| {
        let app = initialize_app(FirebaseOptions::demo(), name).unwrap();
        let client = initialize_app_check(&app, &provider, Some(true)).unwrap();
        let heard = client.on_token_changed(move |news| {
            let news = news.map_or_else(|error| error.code.clone(), |token| token.token.clone());
            line.update(|line| *line = format!("{line} {news}"));
        });
        let asking = client.clone();
        spawn(async move {
            let _ = asking.get_token(false).await;
        });
        held.replace(Some((client, heard)));
    };
    let waiting = move || {
        let app = initialize_app(FirebaseOptions::demo(), "waiting").unwrap();
        let client = initialize_app_check(&app, &provider(0), Some(true)).unwrap();
        spawn(async move {
            timer(MINUTE).await;
            let heard = client.on_token_changed(move |news| {
                let news =
                    news.map_or_else(|error| error.code.clone(), |token| token.token.clone());
                line.update(|line| *line = format!("{line} {news}"));
            });
            timer(60 * MINUTE).await;
            drop(heard);
        });
    };
    let (refreshing, offline, stuck) = (start.clone(), start.clone(), start);
    let button =
        |id: &'static str, press: Box<dyn Fn()>| view().test_id(id).on_press(press).child(text(id));
    view()
        .flex_1()
        .child(button(
            "refreshing",
            Box::new(move || refreshing("refreshing", provider(0))),
        ))
        .child(button(
            "offline",
            Box::new(move || offline("offline", provider(1))),
        ))
        .child(button("waiting", Box::new(waiting)))
        .child(button("stuck", Box::new(move || stuck("stuck", hanging()))))
        .child(button(
            "stop",
            Box::new(move || {
                let client = stopping.borrow().as_ref().map(|(client, _)| client.clone());
                if let Some(client) = client {
                    spawn(async move {
                        let _ = client.set_token_auto_refresh_enabled(false).await;
                    });
                }
            }),
        ))
        .child(text(move || line.get()))
}

fn start(button: &str) -> Headless {
    let mut config = EngineConfig::new(Root::of::<RefreshApp>());
    config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:stop").unwrap();
    app.press(&format!("id:{button}")).unwrap();
    app
}

#[test]
fn a_token_refreshes_before_it_expires_until_refreshing_is_turned_off() {
    let mut app = start("refreshing");
    app.wait_for("text:idle token-1").unwrap();
    app.fast_forward(34 * MINUTE).unwrap();
    app.wait_for("text:idle token-1").unwrap();
    app.fast_forward(MINUTE + Duration::from_secs(1)).unwrap();
    app.wait_for("text:idle token-1 token-2").unwrap();
    app.press("id:stop").unwrap();
    app.fast_forward(600 * MINUTE).unwrap();
    app.wait_for("text:idle token-1 token-2").unwrap();
}

#[test]
fn auto_refresh_asks_for_the_first_token_and_a_new_listener_hears_it() {
    let mut app = start("waiting");
    app.fast_forward(MINUTE + Duration::from_secs(1)).unwrap();
    app.wait_for("text:idle token-1").unwrap();
}

#[test]
fn a_failed_refresh_is_tried_again() {
    let mut app = start("offline");
    app.wait_for("text:idle token-1").unwrap();
    app.fast_forward(35 * MINUTE + Duration::from_secs(1))
        .unwrap();
    app.wait_for("text:idle token-1 app-check/token-error")
        .unwrap();
    app.fast_forward(Duration::from_secs(31)).unwrap();
    app.wait_for("text:idle token-1 app-check/token-error token-3")
        .unwrap();
}

#[test]
fn a_provider_that_never_answers_times_out() {
    let mut app = start("stuck");
    app.fast_forward(Duration::from_secs(31)).unwrap();
    app.wait_for("text:idle core/timeout").unwrap();
}
