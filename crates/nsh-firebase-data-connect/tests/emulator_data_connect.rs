use std::{
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_core::{FirebaseOptions, initialize_app};
use nsh_firebase_data_connect::{
    ConnectorConfig, DataConnectError, DataConnectSettings, EmulatorSettings, FirebaseDataConnect,
    get_data_connect,
};
use nsh_testing::{Headless, UreqNetwork};
use serde_json::{Value, json};

const EXPECTED: &str = r#"done listed=[{"note":{"any":[1]},"rating":4.5,"seenAt":"2024-02-29T12:30:45.500000Z","title":"RUN-1"}] refused=data-connect/unauthorized missing=data-connect/other twice=data-connect/partial-error live=1,2"#;

fn code(result: Result<impl Sized, DataConnectError>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(error) => error.code,
    }
}

async fn round_trip(dc: &FirebaseDataConnect, run: &str) -> Result<String, DataConnectError> {
    let added = json!({
        "title": format!("{run}-1"),
        "rating": 4.5,
        "note": { "any": [1] },
        "seenAt": "2024-02-29T12:30:45.5Z",
    });
    dc.execute_mutation::<Value>("AddMovie", &added).await?;
    let list = dc.query::<Value>("ListMovies", &json!({ "run": run }))?;
    let listed = list.execute().await?.data;
    let refused = dc.execute_query::<Value>("ListMoviesSignedIn", &()).await;
    let missing = dc.execute_query::<Value>("NoSuchQuery", &()).await;
    let twice = json!({ "id": uuid(), "title": format!("twice-{run}") });
    let twice = dc.execute_mutation::<Value>("AddMovieTwice", &twice).await;
    let (sender, mut counts) = tokio::sync::mpsc::unbounded_channel();
    let subscription = list.subscribe(move |result| {
        let _ = sender.send(result.map(|result| result.data["movies"].as_array().map(Vec::len)));
    });
    let mut live = Vec::new();
    while live.len() < 2 {
        let Some(count) = counts.recv().await else {
            break;
        };
        let count = count?.unwrap_or_default().to_string();
        if live.last() == Some(&count) {
            continue;
        }
        live.push(count);
        if live.len() == 1 {
            let second = json!({ "title": format!("{run}-2") });
            dc.execute_mutation::<Value>("AddMovie", &second).await?;
            list.execute().await?;
        }
    }
    drop(subscription);
    let listed = listed["movies"].to_string().replace(run, "RUN");
    Ok(format!(
        "done listed={listed} refused={} missing={} twice={} live={}",
        code(refused),
        code(missing),
        code(twice),
        live.join(","),
    ))
}

fn unique() -> u128 {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let ms = nsh_core::time::unix_ms() as u128;
    (ms << 32) | u128::from(COUNT.fetch_add(1, Ordering::Relaxed))
}

fn uuid() -> String {
    let digits = format!("{:032x}", unique());
    format!(
        "{}-{}-{}-{}-{}",
        &digits[..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..]
    )
}

#[component]
fn SandboxApp() -> impl IntoElement {
    let line = signal(String::from("running"));
    let app = initialize_app(FirebaseOptions::demo(), "data-connect-sandbox").unwrap();
    let config = ConnectorConfig::new("us-west2", "movies", "nsh");
    let data_connect = get_data_connect(&app, config, DataConnectSettings::default());
    data_connect.use_data_connect_emulator("127.0.0.1", 19_399, EmulatorSettings::default());
    spawn(async move {
        line.set(
            match round_trip(&data_connect, &format!("rust{}", unique())).await {
                Ok(summary) => summary,
                Err(error) => format!("failed {error}"),
            },
        );
    });
    view().child(text(move || line.get()))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn queries_mutations_errors_and_live_queries_over_the_live_emulator() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../emulator/dataconnect/start.sh");
    let started = Command::new("bash").arg(script).status().unwrap();
    assert!(started.success());
    let mut config = EngineConfig::new(Root::of::<SandboxApp>());
    config.network = Some(Arc::new(UreqNetwork::new()));
    let mut app = Headless::start(config).unwrap();
    app.wait_for_within(&format!("text:{EXPECTED}"), Duration::from_secs(90))
        .unwrap();
}
