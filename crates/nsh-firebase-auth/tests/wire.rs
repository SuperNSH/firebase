use std::sync::{Arc, Mutex};

use nsh_firebase_auth::{native, web};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, host::HostCallFuture, lock, set_default_host,
    wire_gen as wire,
};
use serde::de::DeserializeOwned;
use serde_json::Value as JsonValue;

#[derive(Default)]
struct Module {
    failing: Mutex<bool>,
    emitted: Mutex<Vec<(String, JsonValue)>>,
}

fn vector(name: &str) -> JsonValue {
    let call = name.rsplit('.').next().unwrap();
    let path = format!(
        "{}/../../contract/vectors/auth/{call}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn args<T: DeserializeOwned>(name: &str, index: usize) -> T {
    serde_json::from_value(vector(name)["args"][index].clone()).unwrap()
}

impl FirebaseHost for Module {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        lock(&self.emitted).push((name.to_owned(), args));
        let vector = vector(name);
        let answer = if *lock(&self.failing) {
            let coded = format!("nshfb2:{}", vector["errors"][0]);
            Err(FirebaseError::from_host_code("ERR", coded))
        } else {
            Ok(vector["replies"][0].clone())
        };
        Box::pin(std::future::ready(answer))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            platform: "ios".to_owned(),
            products: vec!["auth".to_owned(), "messaging".to_owned()],
            features: wire::FEATURES
                .iter()
                .map(|(_, feature)| (*feature).to_owned())
                .collect(),
            configured: true,
            ..Capabilities::default()
        })
    }
}

#[tokio::test]
async fn every_call_emits_its_vector_and_maps_its_error() {
    let module = Arc::new(Module::default());
    set_default_host(Some(Arc::clone(&module) as Arc<dyn FirebaseHost>));
    macro_rules! proves {
        ($name:literal, $vector:literal, $call:expr) => {
            *lock(&module.failing) = false;
            let answered: Result<_, FirebaseError> = $call.await;
            if let Err(error) = answered {
                panic!("{} failed: {error}", $name);
            }
            let (name, emitted) = lock(&module.emitted).last().cloned().unwrap();
            assert_eq!(name, $name);
            assert_eq!(emitted, vector($name)["args"][$vector], "{}", $name);
            *lock(&module.failing) = true;
            let refused: Result<_, FirebaseError> = $call.await;
            let code = refused.err().map(|error| error.code);
            assert_eq!(
                code.as_deref(),
                vector($name)["errors"][0]["code"].as_str(),
                "{}",
                $name
            );
        };
    }
    proves!(
        "firebase.auth.verifyPhone",
        0,
        native::verify_phone(&args("firebase.auth.verifyPhone", 0))
    );
    proves!(
        "firebase.auth.verifyPhone",
        1,
        native::verify_phone(&args("firebase.auth.verifyPhone", 1))
    );
    proves!(
        "firebase.auth.appleSignIn",
        0,
        native::apple_sign_in(&args("firebase.auth.appleSignIn", 0))
    );
    proves!(
        "firebase.auth.googleSignIn",
        0,
        native::google_sign_in(&args("firebase.auth.googleSignIn", 0))
    );
    proves!("firebase.auth.gameCenter", 0, native::game_center_sign_in());
    proves!(
        "firebase.auth.playGames",
        0,
        native::play_games_sign_in(&args("firebase.auth.playGames", 0))
    );
    proves!(
        "firebase.auth.openSession",
        0,
        native::open_session(&args("firebase.auth.openSession", 0))
    );
    proves!(
        "firebase.auth.providerSignIn",
        0,
        native::provider_sign_in(&args("firebase.auth.providerSignIn", 0))
    );
    proves!(
        "firebase.auth.recaptcha",
        0,
        web::recaptcha(&args("firebase.auth.recaptcha", 0))
    );
    proves!("firebase.auth.secureGet", 0, native::secure_get("greeting"));
    proves!(
        "firebase.auth.secureSet",
        0,
        native::secure_set("greeting", "hello")
    );
    proves!(
        "firebase.auth.secureDelete",
        0,
        native::secure_delete("greeting")
    );
    set_default_host(None);
}
