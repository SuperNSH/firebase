use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_firebase_core::host::HostCallFuture;
use nsh_firebase_core::{FirebaseError, FirebaseHost, FirebaseOptions, initialize_app};
use nsh_firebase_remote_config::{NativeRemoteConfig, RemoteConfig, RemoteConfigSettings};
use serde_json::{Value as JsonValue, json};

const CALLS: [&str; 15] = [
    "setDefaults",
    "getDefaults",
    "get",
    "fetchAndActivate",
    "configure",
    "fetch",
    "activate",
    "ensureInitialized",
    "getAll",
    "info",
    "setCustomSignals",
    "reset",
    "setDefaultsFromResource",
    "startUpdates",
    "stopUpdates",
];

struct VectorHost {
    reply: Result<JsonValue, FirebaseError>,
    calls: Mutex<Vec<(String, JsonValue)>>,
}

impl FirebaseHost for VectorHost {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        self.calls.lock().unwrap().push((name.to_owned(), args));
        let reply = self.reply.clone();
        Box::pin(async move { reply })
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }
}

fn vector(call: &str) -> JsonValue {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/vectors/remote-config")
        .join(format!("{call}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn millis(args: &JsonValue, name: &str) -> Duration {
    Duration::from_millis(args[name].as_u64().unwrap())
}

async fn run(
    call: &str,
    args: &JsonValue,
    config: &NativeRemoteConfig,
) -> Result<(), FirebaseError> {
    match call {
        "setDefaults" => config.set_defaults(&args["map"]).await,
        "getDefaults" => config.get_defaults().await.map(drop),
        "get" => config.get(args["key"].as_str().unwrap()).await.map(drop),
        "fetchAndActivate" => config.fetch_and_activate().await.map(drop),
        "configure" => {
            let settings = RemoteConfigSettings {
                minimum_fetch_interval: millis(args, "minimumFetchIntervalMs"),
                fetch_timeout: millis(args, "fetchTimeoutMs"),
            };
            config.set_config_settings(settings).await
        }
        "fetch" => {
            let seconds = args["expirationSeconds"].as_u64().unwrap();
            config.fetch(Some(Duration::from_secs(seconds))).await
        }
        "activate" => config.activate().await.map(drop),
        "ensureInitialized" => config.ensure_initialized().await,
        "getAll" => config.get_all().await.map(drop),
        "info" => config.info().await.map(drop),
        "setCustomSignals" => {
            let signals: BTreeMap<String, JsonValue> =
                serde_json::from_value(args["signals"].clone()).unwrap();
            config.set_custom_signals(&signals).await
        }
        "reset" => config.reset().await,
        "setDefaultsFromResource" => {
            let name = args["name"].as_str().unwrap();
            config.set_defaults_from_resource(name).await
        }
        "startUpdates" => config.start_updates().await,
        _ => config.stop_updates().await,
    }
}

async fn against(
    call: &str,
    args: &JsonValue,
    reply: Result<JsonValue, FirebaseError>,
) -> (Result<(), FirebaseError>, Vec<(String, JsonValue)>) {
    let app = initialize_app(FirebaseOptions::demo(), "secondary").unwrap();
    let host = Arc::new(VectorHost {
        reply,
        calls: Mutex::default(),
    });
    let config = NativeRemoteConfig::for_app(Arc::clone(&host) as Arc<dyn FirebaseHost>, &app);
    let result = run(call, args, &config).await;
    let calls = host.calls.lock().unwrap().clone();
    (result, calls)
}

#[tokio::test]
async fn every_call_emits_its_vector_and_maps_its_error() {
    for call in CALLS {
        let vector = vector(call);
        let args = &vector["args"][0];
        let (result, calls) = against(call, args, Ok(vector["replies"][0].clone())).await;
        assert_eq!(result, Ok(()), "{call}");
        let name = format!("firebase.remote-config.{call}");
        assert_eq!(calls.first(), Some(&(name, args.clone())));

        let failure = format!("nshfb2:{}", vector["errors"][0]);
        let failure = FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", failure);
        let error = against(call, args, Err(failure)).await.0.unwrap_err();
        assert_eq!(
            Some(error.code.as_str()),
            vector["errors"][0]["code"].as_str()
        );
    }
}

#[test]
fn values_read_as_booleans_and_numbers() {
    let text = include_str!("../../../contract/engine-vectors/remote-config/values.json");
    let vectors: Vec<JsonValue> = serde_json::from_str(text).unwrap();
    let config = RemoteConfig::new();
    for vector in vectors {
        config
            .set_defaults(&json!({ "key": vector["value"] }))
            .unwrap();
        let read = (config.get_boolean("key"), config.get_number("key"));
        let expected = (vector["boolean"].as_bool(), vector["number"].as_f64());
        assert_eq!((Some(read.0), Some(read.1)), expected, "{vector}");
    }
}
