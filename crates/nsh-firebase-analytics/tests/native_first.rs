use std::sync::{Arc, Mutex};

use nsh_firebase_analytics::{Analytics, AnalyticsConfig, initialize_analytics};
use nsh_firebase_core::{
    Capabilities, FirebaseApp, FirebaseError, FirebaseHost, FirebaseOptions, host::HostCallFuture,
    initialize_app, set_default_host,
};
use serde_json::{Value as JsonValue, json};

#[derive(Default)]
struct Module(Mutex<u32>);

impl FirebaseHost for Module {
    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        if name == "firebase.analytics.logEvent" {
            *self.0.lock().unwrap() += 1;
        }
        Box::pin(std::future::ready(Ok(json!({ "configured": true }))))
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

fn measurement_protocol(app: &Arc<FirebaseApp>, config: AnalyticsConfig) -> Analytics {
    let url = "http://127.0.0.1:18742";
    Analytics::with_measurement_protocol(app, url, "fake", "G-FAKE", config).unwrap()
}

#[tokio::test]
async fn the_sdk_wins_over_the_measurement_protocol_alone() {
    let module = Arc::new(Module::default());
    set_default_host(Some(Arc::clone(&module) as Arc<dyn FirebaseHost>));
    let app = initialize_app(FirebaseOptions::demo(), "native-first").unwrap();
    let forced = AnalyticsConfig {
        force_pure: true,
        ..AnalyticsConfig::default()
    };
    let collector = Analytics::with_collector(&app, "http://127.0.0.1:18742", Default::default());
    for (name, client, sdk_events) in [
        ("mp", measurement_protocol(&app, Default::default()), 1),
        ("forced mp", measurement_protocol(&app, forced), 0),
        ("collector", collector.unwrap(), 0),
    ] {
        *module.0.lock().unwrap() = 0;
        let analytics = initialize_analytics(client.clone());
        analytics.log_event("tap", None).await.unwrap();
        assert_eq!(*module.0.lock().unwrap(), sdk_events, "{name}");
        assert_eq!(client.pending(), 1 - sdk_events as usize, "{name}");
    }
    set_default_host(None);
}
