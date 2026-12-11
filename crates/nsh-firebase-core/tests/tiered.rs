use std::time::{Duration, SystemTime};

use nsh_core::{JsonValue, prelude::*};
use nsh_engine::{Clock, EngineConfig, HostChannel, Root};
use nsh_firebase_core::{FirebaseError, call_or, default_host, wire_gen as wire};
use nsh_testing::Headless;
use serde_json::json;

const TOKEN: &str = "firebase.messaging.token";
const CAPABILITIES: &str = "firebase.core.capabilities";

#[component]
fn TokenApp() -> impl IntoElement {
    let line = signal("idle".to_owned());
    view()
        .flex_1()
        .child(
            view()
                .test_id("call")
                .on_press(move || {
                    spawn(async move {
                        line.set(describe(default_host().call(TOKEN, json!({})).await));
                    });
                })
                .child(text("call")),
        )
        .child(
            view()
                .test_id("call-or")
                .on_press(move || {
                    spawn(async move {
                        let args = wire::InstallationsGetIdArgs::default();
                        let pure = || async {
                            Ok(wire::InstallationsGetIdReply {
                                id: "pure".to_owned(),
                            })
                        };
                        let reply = call_or::<wire::InstallationsGetId, _>(&args, pure).await;
                        line.set(reply.map_or_else(|error| error.code, |reply| reply.id));
                    });
                })
                .child(text("call or")),
        )
        .child(text(move || line.get()))
}

fn describe(result: Result<JsonValue, FirebaseError>) -> String {
    match result {
        Ok(reply) => format!("token {}", reply["token"].as_str().unwrap_or("none")),
        Err(error) => error.code,
    }
}

fn start(host: HostChannel) -> Headless {
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000);
    start_with_clock(host, Clock::manual(start))
}

fn start_with_clock(host: HostChannel, clock: Clock) -> Headless {
    let root = Root::of::<TokenApp>().capabilities_json(r#"{ "host": true }"#);
    let mut config = EngineConfig::new(root);
    config.clock = clock;
    config.host = host;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:call").unwrap();
    app
}

fn expect(host: HostChannel, line: &str) {
    let mut app = start(host);
    app.press("id:call").unwrap();
    app.wait_for(&format!("text:{line}")).unwrap();
}

fn with_token() -> HostChannel {
    let host = HostChannel::new();
    host.handle(TOKEN, |call| call.resolve(json!({ "token": "host" })));
    host
}

fn listing(products: &[&str]) -> JsonValue {
    json!({
        "protocol": 2,
        "platform": "ios",
        "sdkVersion": "13.1.1",
        "products": products,
        "features": [],
        "configured": true
    })
}

#[test]
fn without_a_host_a_native_call_is_unavailable() {
    expect(HostChannel::new(), "core/unavailable");
}

#[test]
fn a_0_2_0_host_answers() {
    expect(with_token(), "token host");
}

#[test]
fn a_host_that_lists_the_product_answers() {
    let host = with_token();
    host.handle(CAPABILITIES, |call| call.resolve(listing(&["messaging"])));
    expect(host, "token host");
}

#[test]
fn a_host_that_does_not_list_the_product_is_never_asked() {
    let host = with_token();
    host.handle(CAPABILITIES, |call| call.resolve(listing(&["analytics"])));
    expect(host, "core/unavailable");
}

#[test]
fn a_host_that_ignores_the_probe_costs_one_second() {
    let held = std::sync::Mutex::new(Vec::new());
    let host = with_token();
    host.handle(CAPABILITIES, move |call| held.lock().unwrap().push(call));
    let mut app = start_with_clock(host, Clock::system());
    app.press("id:call").unwrap();
    app.wait_for("text:core/unavailable").unwrap();
}

#[test]
fn a_coded_host_failure_keeps_its_code() {
    let host = HostChannel::new();
    host.handle(TOKEN, |call| {
        call.reject(r#"nshfb2:{"code":"messaging/token-failed","message":"no"}"#);
    });
    expect(host, "messaging/token-failed");
}

#[test]
fn what_a_0_2_0_host_does_not_handle_runs_pure() {
    let mut app = start(with_token());
    for _ in 0..2 {
        app.press("id:call-or").unwrap();
        app.wait_for("text:pure").unwrap();
    }
}

#[test]
fn what_a_host_does_not_list_runs_pure() {
    let host = with_token();
    host.handle(CAPABILITIES, |call| call.resolve(listing(&["messaging"])));
    let mut app = start(host);
    app.press("id:call-or").unwrap();
    app.wait_for("text:pure").unwrap();
}

#[test]
fn a_failure_of_a_listed_call_is_not_hidden_by_the_pure_tier() {
    let host = HostChannel::new();
    host.handle(CAPABILITIES, |call| {
        call.resolve(listing(&["installations"]));
    });
    host.handle("firebase.installations.getId", |call| {
        call.reject(r#"nshfb2:{"code":"installations/request-failed","message":"offline"}"#);
    });
    let mut app = start(host);
    app.press("id:call-or").unwrap();
    app.wait_for("text:installations/request-failed").unwrap();
}
