use std::{sync::Arc, time::Duration, time::SystemTime};

use nsh_core::{
    platform::{HttpBody, HttpRequest},
    prelude::*,
};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{FirebaseOptions, initialize_app};
use nsh_firebase_functions::{Functions, FunctionsError, HttpsCallableOptions};
use nsh_testing::{Headless, StubNetwork, StubResponse, StubRoute, WAIT};
use serde_json::Value as JsonValue;

fn url(name: &str) -> String {
    format!("http://127.0.0.1:15001/demo-nsh/us-central1/{name}")
}

fn stub(status: u16, body: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    response
}

fn body_text(request: &HttpRequest) -> String {
    match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    }
}

fn header_of(request: &HttpRequest, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn start_app() -> (Headless, Arc<StubNetwork>) {
    let add = StubRoute::Handler(Arc::new(
        |request: HttpRequest, reply: nsh_testing::StubReply| {
            let body = body_text(&request);
            if body.contains(r#""a":1"#) {
                reply.send(stub(200, r#"{"result":{"sum":3}}"#));
            } else {
                reply.send(stub(
                400,
                r#"{"error":{"status":"INVALID_ARGUMENT","message":"a and b must be numbers"}}"#,
            ));
            }
        },
    ));
    let routes = vec![
        (
            format!("POST {}", url("ping")),
            StubRoute::from(stub(200, r#"{"result":{"pong":true,"sent":null}}"#)),
        ),
        (format!("POST {}", url("add")), add),
        (
            "POST http://lan.test/f".to_owned(),
            StubRoute::from(stub(200, r#"{"result":null}"#)),
        ),
        (
            format!("POST {}", url("weird")),
            StubRoute::from(stub(200, r#"{"error":{"status":"WEIRD","message":"m"}}"#)),
        ),
        (
            format!("POST {}", url("missing")),
            StubRoute::from(stub(
                404,
                "Function us-central1-missing does not exist, valid functions are: ping, add",
            )),
        ),
        (
            format!("POST {}", url("details")),
            StubRoute::from(stub(
                400,
                r#"{"error":{"status":"FAILED_PRECONDITION","message":"no","details":{"quota":9}}}"#,
            )),
        ),
        (format!("POST {}", url("slow")), {
            let mut slow = stub(200, r#"{"result":1}"#);
            slow.delay = Duration::from_secs(600);
            StubRoute::from(slow)
        }),
        (
            format!("POST {}", url("legacy")),
            StubRoute::from(stub(200, r#"{"data":{"old":1}}"#)),
        ),
    ];
    let clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    let network = Arc::new(StubNetwork::new(routes).with_clock(clock.clone()));
    let mut config = EngineConfig::new(Root::of::<FunctionsApp>());
    config.clock = clock;
    config.network = Some(network.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:functions ready").unwrap();
    (app, network)
}

fn wait_text(app: &mut Headless, suffix: &str) {
    app.wait_until(&format!("text ending `{suffix}`"), WAIT, |screen| {
        screen.texts().iter().any(|text| text.ends_with(suffix))
    })
    .unwrap();
}

#[component]
fn FunctionsApp() -> impl IntoElement {
    let line = signal(String::from("functions ready"));
    let app = initialize_app(FirebaseOptions::demo(), "functions-ui").unwrap();
    let functions = Functions::new(&app);

    let run = |line_for_run: Signal<String>,
               functions_for_run: Functions,
               name: &'static str,
               data: JsonValue| {
        spawn(async move {
            match functions_for_run.call(name, data).await {
                Ok(result) => line_for_run.set(format!("fn: {name} ok {}", result)),
                Err(error) => line_for_run.set(format!("fn: {name} err {}", render(&error))),
            }
        });
    };

    let (line_ping, functions_ping) = (line, functions.clone());
    let (line_add, functions_add) = (line, functions.clone());
    let (line_bad, functions_bad) = (line, functions.clone());
    let (line_weird, functions_weird) = (line, functions.clone());
    let (line_missing, functions_missing) = (line, functions.clone());
    let (line_details, functions_details) = (line, functions.clone());
    let (line_legacy, functions_legacy) = (line, functions);

    let slow = |options: HttpsCallableOptions| {
        move || {
            let app = initialize_app(FirebaseOptions::demo(), "functions-ui").unwrap();
            let callable = Functions::new(&app)
                .https_callable("slow")
                .with_options(options);
            spawn(async move {
                match callable.call(JsonValue::Null).await {
                    Ok(_) => line.set("fn: slow ok".to_owned()),
                    Err(error) => line.set(format!("fn: slow err {}", render(&error))),
                }
            });
        }
    };

    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("slow")
                .on_press(slow(HttpsCallableOptions::default()))
                .child(text("slow")),
        )
        .child(
            view()
                .test_id("quick")
                .on_press(slow(HttpsCallableOptions {
                    timeout: Duration::from_secs(2),
                    ..HttpsCallableOptions::default()
                }))
                .child(text("quick")),
        )
        .child(
            view()
                .test_id("tokens")
                .on_press(move || {
                    spawn(async move {
                        send_tokens().await.unwrap();
                        line.set("fn: tokens ok".to_owned());
                    });
                })
                .child(text("tokens")),
        )
        .child(
            view()
                .test_id("ping")
                .on_press(move || run(line_ping, functions_ping.clone(), "ping", JsonValue::Null))
                .child(text("ping")),
        )
        .child(
            view()
                .test_id("add")
                .on_press(move || {
                    run(
                        line_add,
                        functions_add.clone(),
                        "add",
                        serde_json::json!({ "a": 1, "b": 2 }),
                    )
                })
                .child(text("add")),
        )
        .child(
            view()
                .test_id("bad-add")
                .on_press(move || {
                    run(
                        line_bad,
                        functions_bad.clone(),
                        "add",
                        serde_json::json!({ "a": "x", "b": 2 }),
                    )
                })
                .child(text("bad add")),
        )
        .child(
            view()
                .test_id("weird")
                .on_press(move || {
                    run(
                        line_weird,
                        functions_weird.clone(),
                        "weird",
                        JsonValue::Null,
                    )
                })
                .child(text("weird")),
        )
        .child(
            view()
                .test_id("missing")
                .on_press(move || {
                    run(
                        line_missing,
                        functions_missing.clone(),
                        "missing",
                        JsonValue::Null,
                    )
                })
                .child(text("missing")),
        )
        .child(
            view()
                .test_id("details")
                .on_press(move || {
                    run(
                        line_details,
                        functions_details.clone(),
                        "details",
                        JsonValue::Null,
                    )
                })
                .child(text("details")),
        )
        .child(
            view()
                .test_id("legacy")
                .on_press(move || {
                    run(
                        line_legacy,
                        functions_legacy.clone(),
                        "legacy",
                        JsonValue::Null,
                    )
                })
                .child(text("legacy")),
        )
}

async fn send_tokens() -> Result<(), FunctionsError> {
    let app = initialize_app(FirebaseOptions::demo(), "functions-tokens").unwrap();
    app.set_auth_token_provider(|_| Box::pin(async { Ok(Some("id-token".to_owned())) }));
    app.set_app_check_token_provider(|request| {
        let token = if request.limited_use {
            "once-token"
        } else {
            "check-token"
        };
        Box::pin(async move { Ok(Some(token.to_owned())) })
    });
    let careful = Functions::new(&app)
        .with_messaging_token(|| Box::pin(async { Some("push-token".to_owned()) }));
    let careless = Functions::new(&app)
        .with_auth(|| Some("own-token".to_owned()))
        .allow_insecure_token_attachment(true);
    let limited = HttpsCallableOptions {
        limited_use_app_check_tokens: true,
        ..HttpsCallableOptions::default()
    };
    let ping = careful.https_callable("ping");
    ping.call(JsonValue::Null).await?;
    ping.with_options(limited).call(JsonValue::Null).await?;
    for functions in [careful, careless] {
        functions
            .https_callable_from_url("http://lan.test/f")
            .call(JsonValue::Null)
            .await?;
    }
    Ok(())
}

fn render(error: &FunctionsError) -> String {
    match &error.details {
        Some(details) => format!("{} details={}", error, details),
        None => error.to_string(),
    }
}

#[test]
fn the_request_speaks_the_callable_wire_protocol() {
    let (mut app, network) = start_app();
    app.press("id:add").unwrap();
    wait_text(&mut app, "fn: add ok {\"sum\":3}");

    let requests = network.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, url("add"));
    assert_eq!(
        header_of(request, "Content-Type").as_deref(),
        Some("application/json")
    );
    assert_eq!(body_text(request), r#"{"data":{"a":1,"b":2}}"#);
}

#[test]
fn absent_data_is_null_in_the_body() {
    let (mut app, network) = start_app();
    app.press("id:ping").unwrap();
    wait_text(&mut app, "fn: ping ok {\"pong\":true,\"sent\":null}");

    let requests = network.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, url("ping"));
    assert_eq!(body_text(&requests[0]), r#"{"data":null}"#);
}

#[test]
fn a_backend_error_maps_to_the_functions_code() {
    let (mut app, _network) = start_app();
    app.press("id:bad-add").unwrap();
    wait_text(
        &mut app,
        "fn: add err functions/invalid-argument: a and b must be numbers [400]",
    );
}

#[test]
fn an_unknown_backend_status_is_internal() {
    let (mut app, _network) = start_app();
    app.press("id:weird").unwrap();
    wait_text(
        &mut app,
        "fn: weird err functions/internal: Unknown backend error status: WEIRD [200]",
    );
}

#[test]
fn a_missing_function_is_not_found() {
    let (mut app, _network) = start_app();
    app.press("id:missing").unwrap();
    wait_text(
        &mut app,
        "fn: missing err functions/not-found: not-found [404]",
    );
}

#[test]
fn details_reach_the_error() {
    let (mut app, _network) = start_app();
    app.press("id:details").unwrap();
    wait_text(
        &mut app,
        "fn: details err functions/failed-precondition: no [400] details={\"quota\":9}",
    );
}

#[test]
fn a_data_shaped_answer_maps() {
    let (mut app, _network) = start_app();
    app.press("id:legacy").unwrap();
    wait_text(&mut app, "fn: legacy ok {\"old\":1}");
}

#[test]
fn a_call_gives_up_after_seventy_seconds() {
    let (mut app, _network) = start_app();
    app.press("id:slow").unwrap();
    app.run_for(Duration::from_secs(69)).unwrap();
    assert!(app.shows("functions ready"));
    app.run_for(Duration::from_secs(2)).unwrap();
    wait_text(
        &mut app,
        "fn: slow err functions/deadline-exceeded: the function did not answer in time",
    );
}

#[test]
fn a_call_keeps_its_own_timeout() {
    let (mut app, _network) = start_app();
    app.press("id:quick").unwrap();
    app.run_for(Duration::from_secs(3)).unwrap();
    wait_text(
        &mut app,
        "fn: slow err functions/deadline-exceeded: the function did not answer in time",
    );
}

#[test]
fn tokens_go_with_a_call_but_not_in_the_clear_to_another_machine() {
    let (mut app, network) = start_app();
    app.press("id:tokens").unwrap();
    wait_text(&mut app, "fn: tokens ok");
    let sent: Vec<Vec<Option<String>>> = network
        .requests()
        .iter()
        .map(|request| {
            [
                "Authorization",
                "X-Firebase-AppCheck",
                "Firebase-Instance-ID-Token",
            ]
            .iter()
            .map(|name| header_of(request, name))
            .collect()
        })
        .collect();
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        sent,
        [
            vec![
                some("Bearer id-token"),
                some("check-token"),
                some("push-token")
            ],
            vec![
                some("Bearer id-token"),
                some("once-token"),
                some("push-token")
            ],
            vec![None, None, None],
            vec![some("Bearer own-token"), some("check-token"), None],
        ]
    );
}
