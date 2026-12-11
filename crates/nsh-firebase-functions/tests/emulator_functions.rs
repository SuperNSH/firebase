use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_core::{FirebaseOptions, initialize_app};
use nsh_firebase_functions::{Functions, FunctionsError, HttpsCallableOptions};
use nsh_testing::{Headless, UreqNetwork};

const EXPECTED: &str =
    "sandbox ok ping-pong=true ping-sent-from=sandbox add-sum=5 missing=functions/not-found";

const EXPECTED_MORE: &str = r#"sandbox more fail=functions/failed-precondition {"quota":9} slow=functions/deadline-exceeded count=[{"n":1},{"n":2},{"n":3}] {"total":3} refused=functions/out-of-range {"to":-1} whole={"sum":5}"#;

fn summary_line() -> &'static OnceLock<String> {
    static LINE: OnceLock<String> = OnceLock::new();
    &LINE
}

#[component]
fn SandboxApp() -> impl IntoElement {
    let line = signal(String::from("sandbox running"));
    let line_for_run = line;
    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("go")
                .on_press(move || {
                    let line = line_for_run;
                    let app = initialize_app(FirebaseOptions::demo(), "functions-sandbox").unwrap();
                    let functions = Functions::new(&app);
                    spawn(async move {
                        let summary = match round_trip(&functions).await {
                            Ok(summary) => summary,
                            Err(error) => format!("sandbox err {error}"),
                        };
                        let _ = summary_line().set(summary.clone());
                        line.set(summary);
                    });
                })
                .child(text("go")),
        )
}

async fn round_trip(functions: &Functions) -> Result<String, FunctionsError> {
    let ping = functions
        .call("ping", serde_json::json!({ "from": "sandbox" }))
        .await?;
    let pong = ping.get("pong").and_then(|pong| pong.as_bool());
    let sent_from = ping
        .get("sent")
        .and_then(|sent| sent.get("from"))
        .and_then(|from| from.as_str());
    if pong != Some(true) || sent_from != Some("sandbox") {
        return Err(FunctionsError::new(
            "functions/unknown",
            format!("ping echoed a wrong shape: {ping}"),
        ));
    }

    let add = functions
        .call("add", serde_json::json!({ "a": 2, "b": 3 }))
        .await?;
    let sum = add.get("sum").and_then(|sum| sum.as_f64());
    if sum != Some(5.0) {
        return Err(FunctionsError::new(
            "functions/unknown",
            format!("add returned a wrong shape: {add}"),
        ));
    }

    let missing = functions.call("missing", serde_json::Value::Null).await;
    let missing_code = missing.err().map(|error| error.code).unwrap_or_default();

    Ok(format!(
        "sandbox ok ping-pong={} ping-sent-from={} add-sum={} missing={}",
        pong.unwrap_or_default(),
        sent_from.unwrap_or_default(),
        sum.unwrap_or_default(),
        missing_code,
    ))
}

fn code(result: Result<serde_json::Value, FunctionsError>) -> String {
    match result {
        Ok(value) => value.to_string(),
        Err(error) => match error.details {
            Some(details) => format!("{} {details}", error.code),
            None => error.code,
        },
    }
}

async fn more(functions: &Functions) -> Result<String, FunctionsError> {
    let fail = functions.call("fail", serde_json::Value::Null).await;
    let hurried = HttpsCallableOptions {
        timeout: Duration::from_millis(1_500),
        ..HttpsCallableOptions::default()
    };
    let slow = functions.https_callable("slow").with_options(hurried);
    let slow = slow.call(serde_json::Value::Null).await;
    let mut count = functions
        .stream("count", serde_json::json!({ "to": 3 }))
        .await?;
    let mut chunks = Vec::new();
    while let Some(chunk) = count.next().await {
        chunks.push(chunk?);
    }
    let counted = count.data().await?;
    let refused = functions.stream("count", serde_json::json!({ "to": -1 }));
    let refused = refused.await?.data().await;
    let whole = functions.stream("add", serde_json::json!({ "a": 2, "b": 3 }));
    let whole = whole.await?.data().await;
    Ok(format!(
        "sandbox more fail={} slow={} count={} {counted} refused={} whole={}",
        code(fail),
        code(slow),
        serde_json::Value::Array(chunks),
        code(refused),
        code(whole),
    ))
}

#[component]
fn MoreApp() -> impl IntoElement {
    let line = signal(String::from("sandbox running"));
    let app = initialize_app(FirebaseOptions::demo(), "functions-sandbox").unwrap();
    let functions = Functions::new(&app);
    spawn(async move {
        line.set(match more(&functions).await {
            Ok(summary) => summary,
            Err(error) => format!("sandbox err {error}"),
        });
    });
    view().child(text(move || line.get()))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn error_details_a_timeout_and_streams_over_the_live_emulator() {
    let mut config = EngineConfig::new(Root::of::<MoreApp>());
    config.network = Some(Arc::new(UreqNetwork::new()));
    let mut app = Headless::start(config).unwrap();
    app.wait_for_within(&format!("text:{EXPECTED_MORE}"), Duration::from_secs(120))
        .unwrap();
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn ping_add_and_missing_function_over_the_live_emulator() {
    let mut config = EngineConfig::new(Root::of::<SandboxApp>());
    config.network = Some(Arc::new(UreqNetwork::new()));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:sandbox running").unwrap();
    app.press("id:go").unwrap();
    app.wait_for_within(&format!("text:{EXPECTED}"), Duration::from_secs(120))
        .unwrap();
    assert_eq!(summary_line().get().map(String::as_str), Some(EXPECTED));
}
