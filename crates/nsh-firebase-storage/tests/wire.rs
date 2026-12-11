use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use nsh_core::{JsonValue, prelude::*};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, host::HostCallFuture,
    initialize_app, set_default_host,
};
use nsh_firebase_storage::FirebaseStorage;
use nsh_testing::Headless;
use serde_json::json;

const COPY_URI: &str = "firebase.storage.copyUri";

fn vector() -> JsonValue {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/vectors/storage/copyUri.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[derive(Default)]
struct FilesHost {
    emitted: Mutex<Vec<JsonValue>>,
}

impl FirebaseHost for FilesHost {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        if name != COPY_URI {
            return Box::pin(std::future::ready(Ok(json!({ "configured": true }))));
        }
        let mut emitted = self.emitted.lock().unwrap();
        emitted.push(args);
        let vector = vector();
        let answer = if emitted.len() == 1 {
            Ok(vector["replies"][0].clone())
        } else {
            let failure = format!("nshfb2:{}", vector["errors"][0]);
            Err(FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", failure))
        };
        Box::pin(std::future::ready(answer))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            products: vec!["storage".to_owned()],
            features: vec!["files".to_owned()],
            ..Capabilities::default()
        })
    }
}

async fn put_uri() -> String {
    let app = initialize_app(FirebaseOptions::demo(), "storage-wire").unwrap();
    let storage = FirebaseStorage::new(&app).unwrap();
    let uri = vector()["args"][0]["uri"].as_str().unwrap().to_owned();
    match storage
        .r#ref("copy.bin")
        .put_file(&uri, None)
        .finished()
        .await
    {
        Ok(_) => "uploaded".to_owned(),
        Err(error) => error.to_string(),
    }
}

#[component]
fn CopyApp() -> impl IntoElement {
    let line = signal(String::from("running"));
    spawn(async move {
        let copied = put_uri().await;
        let refused = put_uri().await;
        line.set(format!("{copied} then {refused}"));
    });
    view().flex_1().child(text(move || line.get()))
}

#[test]
fn a_content_uri_is_copied_by_the_native_module() {
    let host = Arc::new(FilesHost::default());
    set_default_host(Some(host.clone()));
    let mut config = EngineConfig::new(Root::of::<CopyApp>());
    config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    let mut app = Headless::start(config).unwrap();
    app.wait_for(
        "text:storage/file-not-found: there is no file at the path then storage/file-not-found: the host failed",
    )
    .unwrap();
    let args = vector()["args"][0].clone();
    assert_eq!(*host.emitted.lock().unwrap(), vec![args.clone(), args]);
}
