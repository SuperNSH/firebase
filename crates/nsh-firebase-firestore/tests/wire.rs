use std::{
    cell::RefCell,
    fs,
    future::Future,
    path::Path,
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use nsh_firebase_core::{FirebaseApp, FirebaseOptions, initialize_app};
use nsh_firebase_firestore::{
    Fields, Firestore, FirestoreSettings, LoadBundleTaskProgress, PipelineSnapshot, TaskState,
    Value, decode_value, initialize_firestore,
};
use serde_json::{Value as JsonValue, json};

fn app() -> Arc<FirebaseApp> {
    initialize_app(FirebaseOptions::demo(), "firestore-wire").unwrap()
}

fn memory_firestore(name: &str) -> Firestore {
    let settings = FirestoreSettings {
        persistence: Some(false),
        ..FirestoreSettings::default()
    };
    initialize_firestore(&app(), &settings, Some(name)).unwrap()
}

fn vectors(name: &str) -> JsonValue {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/engine-vectors/firestore")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn list(value: &JsonValue) -> &[JsonValue] {
    value.as_array().unwrap()
}

fn text(value: &JsonValue) -> &str {
    value.as_str().unwrap()
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the call waited although it needs no network"),
    }
}

fn decoded(fields: &JsonValue, firestore: &Firestore) -> Fields {
    fields
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, wire)| (key.clone(), decode_value(wire, firestore).unwrap()))
        .collect()
}

fn progress_json(progress: &LoadBundleTaskProgress) -> JsonValue {
    let state = match progress.task_state {
        TaskState::Running => "Running",
        TaskState::Success => "Success",
        TaskState::Error => "Error",
    };
    json!({
        "documentsLoaded": progress.documents_loaded,
        "totalDocuments": progress.total_documents,
        "bytesLoaded": progress.bytes_loaded,
        "totalBytes": progress.total_bytes,
        "taskState": state,
    })
}

#[test]
fn bundles_load_through_the_public_api() {
    for (number, case) in list(&vectors("bundles.json")["cases"]).iter().enumerate() {
        let name = text(&case["name"]);
        let firestore = memory_firestore(&format!("bundle-{number}"));
        for load in list(&case["loads"]) {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let task = firestore
                .load_bundle(text(&load["bundle"]))
                .on_progress(move |progress| sink.borrow_mut().push(progress_json(progress)));
            match (ready(task.wait()), load["code"].as_str()) {
                (Ok(_), None) => assert_eq!(json!(*seen.borrow()), load["progress"], "{name}"),
                (Err(error), Some(code)) => {
                    assert_eq!(error.code, code, "{name}");
                    let last = seen.borrow().last().cloned().unwrap();
                    assert_eq!(last["taskState"], "Error", "{name}");
                }
                (result, code) => panic!("{name}: {result:?}, wanted {code:?}"),
            }
        }
        for lookup in list(&case["lookups"]) {
            let reference = firestore.doc(text(&lookup["path"])).unwrap();
            let snapshot = ready(reference.get_from_cache());
            if lookup["unknown"] == true {
                assert_eq!(
                    snapshot.unwrap_err().code,
                    "firestore/unavailable",
                    "{name}"
                );
                continue;
            }
            let snapshot = snapshot.unwrap();
            assert!(snapshot.metadata().from_cache, "{name}");
            if lookup["missing"] == true {
                assert!(!snapshot.exists(), "{name}");
                continue;
            }
            let wanted = decoded(&lookup["fields"], &firestore);
            assert_eq!(snapshot.data(), Some(&wanted), "{name}");
        }
        for spec in case["namedQueries"].as_array().into_iter().flatten() {
            let found = ready(firestore.named_query(text(&spec["name"]))).unwrap();
            if spec["missing"] == true {
                assert!(found.is_none(), "{name}");
                continue;
            }
            let structured = found.unwrap().structured_query().unwrap();
            assert_eq!(structured, spec["structured"], "{name}");
        }
    }
}

#[test]
fn index_configuration_is_checked_through_the_public_api() {
    let firestore = memory_firestore("indexes");
    for case in list(&vectors("indexes.json")["cases"]) {
        let name = text(&case["name"]);
        let config = match &case["config"] {
            JsonValue::String(config) => config.clone(),
            config => config.to_string(),
        };
        let result = ready(firestore.set_index_configuration(&config));
        match case["code"].as_str() {
            Some(code) => assert_eq!(result.unwrap_err().code, code, "{name}"),
            None => result.unwrap(),
        }
    }
}

#[test]
fn pipeline_responses_decode_through_the_public_api() {
    let firestore = memory_firestore("pipelines");
    let pipeline = firestore.pipeline().collection("cities").unwrap();
    for case in list(&vectors("pipelines.json")["responses"]) {
        let name = text(&case["name"]);
        let result = PipelineSnapshot::from_response(&pipeline, list(&case["response"]));
        let Some(results) = case["results"].as_array() else {
            assert_eq!(result.unwrap_err().code, text(&case["code"]), "{name}");
            continue;
        };
        let snapshot = result.unwrap();
        assert_eq!(snapshot.results().len(), results.len(), "{name}");
        for (found, wanted) in snapshot.results().iter().zip(results) {
            assert_eq!(json!(found.id()), wanted["id"], "{name}");
            let paths = found.reference().map(|reference| reference.path());
            assert_eq!(json!(paths), wanted["path"], "{name}");
            for (key, value) in wanted["data"].as_object().unwrap() {
                let expected = match value {
                    JsonValue::Number(number) => Value::Integer(number.as_i64().unwrap()),
                    other => Value::String(text(other).to_owned()),
                };
                assert_eq!(found.get(key.as_str()).unwrap(), Some(&expected), "{name}");
            }
        }
        assert_eq!(
            snapshot.execution_time().is_some(),
            !case["executionTime"].is_null(),
            "{name}"
        );
    }
}
