use std::path::Path;
use std::sync::{Arc, Mutex};

use nsh_firebase_core::host::HostCallFuture;
use nsh_firebase_core::{FirebaseError, FirebaseHost, FirebaseOptions, initialize_app};
use nsh_firebase_installations::{Installations, MemoryStore};
use serde_json::Value as JsonValue;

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
        .join("../../contract/vectors/installations")
        .join(format!("{call}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

async fn run(call: &str, installations: &Installations) -> Result<(), FirebaseError> {
    match call {
        "getId" => installations.get_id().await.map(drop),
        "getToken" => installations.get_token(true).await.map(drop),
        _ => installations.delete().await,
    }
}

async fn against(
    call: &str,
    reply: Result<JsonValue, FirebaseError>,
) -> (Result<(), FirebaseError>, Vec<(String, JsonValue)>) {
    let app = initialize_app(FirebaseOptions::demo(), "secondary").unwrap();
    let host = Arc::new(VectorHost {
        reply,
        calls: Mutex::default(),
    });
    let store = Arc::new(MemoryStore::new());
    let installations = Installations::new(app, store, Arc::clone(&host) as Arc<dyn FirebaseHost>);
    let result = run(call, &installations).await;
    let calls = host.calls.lock().unwrap().clone();
    (result, calls)
}

#[tokio::test]
async fn every_call_emits_its_vector_and_maps_its_error() {
    for call in ["getId", "getToken", "delete"] {
        let vector = vector(call);
        let (result, calls) = against(call, Ok(vector["replies"][0].clone())).await;
        assert_eq!(result, Ok(()), "{call}");
        let name = format!("firebase.installations.{call}");
        assert_eq!(calls, [(name, vector["args"][0].clone())]);

        let failure = format!("nshfb2:{}", vector["errors"][0]);
        let failure = FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", failure);
        let error = against(call, Err(failure)).await.0.unwrap_err();
        assert_eq!(
            Some(error.code.as_str()),
            vector["errors"][0]["code"].as_str()
        );
    }
}
