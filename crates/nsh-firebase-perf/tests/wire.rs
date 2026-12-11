use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use nsh_firebase_core::{Capabilities, FirebaseError, FirebaseHost, host::HostCallFuture};
use nsh_firebase_perf::{NetworkEvent, Perfmon};
use serde_json::{Value as JsonValue, json};

fn vector(name: &str) -> JsonValue {
    let file = name.replace("firebase.perf.", "../../contract/vectors/perf/");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{file}.json"));
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[derive(Default)]
struct Module {
    failing: Mutex<bool>,
    calls: Mutex<Vec<(String, JsonValue)>>,
}

impl Module {
    fn emitted(&self, name: &str) -> Option<JsonValue> {
        let calls = self.calls.lock().unwrap();
        let call = calls.iter().rev().find(|(called, _)| called == name);
        call.map(|(_, args)| args.clone())
    }
}

impl FirebaseHost for Module {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        self.calls.lock().unwrap().push((name.to_owned(), args));
        if name.starts_with("firebase.core.") {
            return Box::pin(std::future::ready(Ok(json!({ "configured": true }))));
        }
        let vector = vector(name);
        let error = &vector["errors"][0];
        let answer = if *self.failing.lock().unwrap() {
            Err(FirebaseError::from_coded_message(&format!("nshfb2:{error}")).unwrap())
        } else {
            Ok(vector["replies"][0].clone())
        };
        Box::pin(std::future::ready(answer))
    }

    fn post(&self, name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        panic!("{name} must be a call with an answer");
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            protocol: 2,
            products: vec!["perf".to_owned()],
            ..Capabilities::default()
        })
    }
}

fn uncovered(covered: &[&str]) -> Vec<String> {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/vectors/perf");
    fs::read_dir(files)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .map(|file| format!("firebase.perf.{}", file.trim_end_matches(".json")))
        .filter(|name| !covered.contains(&name.as_str()))
        .collect()
}

macro_rules! covers {
    ($module:ident, $covered:ident, $name:literal, $index:literal, $run:expr) => {
        *$module.failing.lock().unwrap() = false;
        if let Err(error) = $run.await {
            panic!("{} failed: {error}", $name);
        }
        assert_eq!(
            $module.emitted($name).as_ref(),
            Some(&vector($name)["args"][$index]),
            "{}",
            $name
        );
        *$module.failing.lock().unwrap() = true;
        let Err(error) = $run.await else {
            panic!("{} swallowed a native failure", $name);
        };
        assert_eq!(
            Some(error.code.as_str()),
            vector($name)["errors"][0]["code"].as_str(),
            "{}",
            $name
        );
        $covered.push($name);
    };
}

const URL: &str = "https://app.example.test/callback";

fn event() -> NetworkEvent {
    NetworkEvent {
        id: "evt-1".to_owned(),
        method: "GET".to_owned(),
        url: format!("{URL}?key=secret"),
        host: "app.example.test".to_owned(),
        path: "/callback".to_owned(),
        status: Some(3),
        started_at_ms: 1_767_258_000_000,
        duration_ms: 1.5,
        ttfb_ms: None,
        request_bytes: Some(3),
        response_bytes: Some(3),
        error: None,
        initiator: None,
    }
}

async fn full_trace(perfmon: &Arc<Perfmon>) -> Result<(), FirebaseError> {
    let trace = perfmon.start_trace("sample").await?;
    trace.put_metric("sample", 2.0);
    trace.increment_metric("sample", 1.0);
    trace.put_metric("gone", 1.0);
    trace.remove_metric("gone");
    trace.put_attribute("sample", "sample")?;
    Arc::clone(&trace).stop().await?;
    trace.stop().await.map(drop)
}

async fn full_metric(perfmon: &Arc<Perfmon>) -> Result<(), FirebaseError> {
    let metric = perfmon.http_metric(&format!("{URL}?key=secret"), "get");
    metric.start().await?;
    metric.set_http_response_code(3);
    metric.set_request_payload_size(3);
    metric.set_response_payload_size(3);
    metric.set_response_content_type("contentType");
    metric.put_attribute("sample", "sample")?;
    metric.stop().await?;
    metric.stop().await
}

async fn bare_trace(perfmon: &Arc<Perfmon>) -> Result<(), FirebaseError> {
    perfmon.start_trace("sample").await?.stop().await.map(drop)
}

async fn bare_metric(perfmon: &Arc<Perfmon>) -> Result<(), FirebaseError> {
    let metric = perfmon.http_metric(URL, "GET");
    metric.start().await?;
    metric.stop().await
}

async fn screen(perfmon: &Arc<Perfmon>) -> Result<(), FirebaseError> {
    let trace = perfmon.start_screen_trace("sample").await?;
    trace.stop().await?;
    trace.stop().await
}

#[tokio::test]
async fn every_call_matches_its_vector() {
    let module = Arc::new(Module::default());
    let perfmon = Perfmon::new(Arc::clone(&module) as Arc<dyn FirebaseHost>, None);
    let mut covered = Vec::new();
    covers!(
        module,
        covered,
        "firebase.perf.startTrace",
        0,
        perfmon.start_trace("sample")
    );
    covers!(
        module,
        covered,
        "firebase.perf.stopTrace",
        0,
        full_trace(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.stopTrace",
        1,
        bare_trace(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.startHttpMetric",
        0,
        full_metric(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.stopHttpMetric",
        0,
        full_metric(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.stopHttpMetric",
        1,
        bare_metric(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.recordHttpMetric",
        0,
        perfmon.record_http_metric(event())
    );
    covers!(
        module,
        covered,
        "firebase.perf.setCollectionEnabled",
        0,
        perfmon.set_performance_collection_enabled(true)
    );
    covers!(
        module,
        covered,
        "firebase.perf.isCollectionEnabled",
        0,
        perfmon.is_performance_collection_enabled()
    );
    covers!(
        module,
        covered,
        "firebase.perf.setInstrumentationEnabled",
        0,
        perfmon.set_instrumentation_enabled(true)
    );
    covers!(
        module,
        covered,
        "firebase.perf.startScreenTrace",
        0,
        screen(&perfmon)
    );
    covers!(
        module,
        covered,
        "firebase.perf.stopScreenTrace",
        0,
        screen(&perfmon)
    );
    assert_eq!(uncovered(&covered), Vec::<String>::new());

    let records = serde_json::to_string(&perfmon.records()).unwrap();
    assert!(!records.contains("secret"));
}

#[tokio::test]
async fn a_second_stop_is_one_call_and_the_same_record() {
    let module = Arc::new(Module::default());
    let perfmon = Perfmon::new(Arc::clone(&module) as Arc<dyn FirebaseHost>, None);
    let trace = perfmon.trace("sample");
    assert_eq!(
        Arc::clone(&trace).stop().await.unwrap_err().code,
        "core/invalid-argument"
    );
    trace.start().await.unwrap();
    trace.start().await.unwrap();
    let first = Arc::clone(&trace).stop().await.unwrap();
    let second = trace.stop().await.unwrap();
    assert_eq!(first, second);
    assert_eq!(module.calls.lock().unwrap().len(), 2);
    assert_eq!(perfmon.records().len(), 1);
}
