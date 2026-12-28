use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use nsh_firebase_analytics::{Consent, ConsentStatus, get_analytics, is_supported};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, host::HostCallFuture,
    initialize_app, set_default_host,
};
use serde_json::{Value as JsonValue, json};

fn vector(name: &str) -> JsonValue {
    let file = name.replace("firebase.analytics.", "../../contract/vectors/analytics/");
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
            products: vec!["analytics".to_owned()],
            ..Capabilities::default()
        })
    }
}

fn uncovered(covered: &[&str]) -> Vec<String> {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/vectors/analytics");
    fs::read_dir(files)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .map(|file| format!("firebase.analytics.{}", file.trim_end_matches(".json")))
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
    let app = initialize_app(FirebaseOptions::demo(), "analytics-wire").unwrap();
    let analytics = get_analytics(&app);
    assert!(!is_supported().await);
    let error = analytics.log_event("sample", None).await.unwrap_err();
    assert_eq!(error.code, "core/unavailable");

    let module = Arc::new(Module::default());
    set_default_host(Some(Arc::clone(&module) as Arc<dyn FirebaseHost>));
    assert!(is_supported().await);
    let params = json!({ "title": "one", "count": 2 });
    let granted = Consent {
        analytics_storage: ConsentStatus::Granted,
        ad_storage: Some(ConsentStatus::Granted),
        ad_user_data: Some(ConsentStatus::Granted),
        ad_personalization: Some(ConsentStatus::Granted),
    };
    let mut covered = Vec::new();
    covers!(
        module,
        covered,
        "firebase.analytics.logEvent",
        0,
        analytics.log_event("sample", Some(params.clone()))
    );
    covers!(
        module,
        covered,
        "firebase.analytics.logScreenView",
        0,
        analytics.log_screen_view("screenName", Some("screenClass"), Some(params.clone()))
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setUserId",
        0,
        analytics.set_user_id(Some("userId"))
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setUserId",
        1,
        analytics.set_user_id(None)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setUserProperty",
        0,
        analytics.set_user_property("sample", json!("hello"))
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setUserProperty",
        1,
        analytics.set_user_property("sample", JsonValue::Null)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setUserProperty",
        0,
        analytics.set_user_properties(&[("sample".to_owned(), json!("hello"))])
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setConsent",
        0,
        analytics.set_consent(granted)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setCollectionEnabled",
        0,
        analytics.set_analytics_collection_enabled(true)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setSessionTimeout",
        0,
        analytics.set_session_timeout_duration(1_767_258_000_000)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.resetData",
        0,
        analytics.reset_analytics_data()
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setDefaultEventParameters",
        0,
        analytics.set_default_event_parameters(Some(params.clone()))
    );
    covers!(
        module,
        covered,
        "firebase.analytics.setDefaultEventParameters",
        1,
        analytics.set_default_event_parameters(None)
    );
    covers!(
        module,
        covered,
        "firebase.analytics.appInstanceId",
        0,
        analytics.get_app_instance_id()
    );
    covers!(
        module,
        covered,
        "firebase.analytics.sessionId",
        0,
        analytics.get_session_id()
    );
    covers!(
        module,
        covered,
        "firebase.analytics.getGoogleAnalyticsClientId",
        0,
        analytics.get_google_analytics_client_id()
    );
    covers!(
        module,
        covered,
        "firebase.analytics.logTransaction",
        0,
        analytics.log_transaction("transactionId")
    );
    covers!(
        module,
        covered,
        "firebase.analytics.initiateOnDeviceConversion",
        0,
        analytics.initiate_on_device_conversion_measurement_with_email_address("hello")
    );
    assert_eq!(uncovered(&covered), Vec::<String>::new());

    *module.failing.lock().unwrap() = false;
    let sent = || {
        module
            .emitted("firebase.analytics.initiateOnDeviceConversion")
            .unwrap()
    };
    analytics
        .initiate_on_device_conversion_measurement_with_hashed_email_address("a1")
        .await
        .unwrap();
    assert_eq!(sent(), json!({ "kind": "hashedEmail", "value": "a1" }));
    analytics
        .initiate_on_device_conversion_measurement_with_phone_number("+14155550101")
        .await
        .unwrap();
    assert_eq!(sent(), json!({ "kind": "phone", "value": "+14155550101" }));
    analytics
        .initiate_on_device_conversion_measurement_with_hashed_phone_number("b2")
        .await
        .unwrap();
    assert_eq!(sent(), json!({ "kind": "hashedPhone", "value": "b2" }));

    let debug = analytics.set_debug_view_enabled(true).await.unwrap_err();
    assert_eq!(debug.code, "core/unavailable");
    let purchase = analytics
        .log_in_app_purchase(nsh_firebase_analytics::InAppPurchaseParams::default())
        .await;
    assert_eq!(purchase.unwrap_err().code, "core/unavailable");
    set_default_host(None);
}
