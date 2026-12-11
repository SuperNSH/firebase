use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use nsh_firebase_core::{Capabilities, FirebaseError, FirebaseHost, host::HostCallFuture};
use nsh_firebase_crashlytics::{Crashlytics, ErrorFrame, RecordError};
use serde_json::{Value as JsonValue, json};

fn vector(name: &str) -> JsonValue {
    let file = name.replace(
        "firebase.crashlytics.",
        "../../contract/vectors/crashlytics/",
    );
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
            products: vec!["crashlytics".to_owned()],
            ..Capabilities::default()
        })
    }
}

fn uncovered(covered: &[&str]) -> Vec<String> {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/vectors/crashlytics");
    fs::read_dir(files)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .map(|file| format!("firebase.crashlytics.{}", file.trim_end_matches(".json")))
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

#[tokio::test]
async fn every_call_matches_its_vector() {
    let module = Arc::new(Module::default());
    let crashlytics = Crashlytics::new(Arc::clone(&module) as Arc<dyn FirebaseHost>);
    let full = RecordError::new(41, "sample message")
        .name("sample")
        .stack("stack")
        .frame(ErrorFrame {
            file: "file".to_owned(),
            line: 3,
            column: Some(3),
            method: "GET".to_owned(),
        })
        .fatal(true)
        .reason("reason")
        .information("information");
    let mut covered = Vec::new();
    covers!(
        module,
        covered,
        "firebase.crashlytics.log",
        0,
        crashlytics.log("sample message")
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.setUserId",
        0,
        crashlytics.set_user_id("id-1")
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.setCustomKey",
        0,
        crashlytics.set_attribute("greeting", json!("hard"))
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.recordError",
        0,
        crashlytics.record_error(&full)
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.recordError",
        1,
        crashlytics.record_error(&RecordError::message("sample message"))
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.crash",
        0,
        crashlytics.crash()
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.setCollectionEnabled",
        0,
        crashlytics.set_crashlytics_collection_enabled(true)
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.isCollectionEnabled",
        0,
        crashlytics.is_crashlytics_collection_enabled()
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.checkForUnsentReports",
        0,
        crashlytics.check_for_unsent_reports()
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.deleteUnsentReports",
        0,
        crashlytics.delete_unsent_reports()
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.sendUnsentReports",
        0,
        crashlytics.send_unsent_reports()
    );
    covers!(
        module,
        covered,
        "firebase.crashlytics.didCrashDuringPreviousExecution",
        0,
        crashlytics.did_crash_on_previous_execution()
    );
    assert_eq!(uncovered(&covered), Vec::<String>::new());

    *module.failing.lock().unwrap() = false;
    assert!(crashlytics.check_for_unsent_reports().await.unwrap());
    assert!(
        crashlytics
            .is_crashlytics_collection_enabled()
            .await
            .unwrap()
    );
}
