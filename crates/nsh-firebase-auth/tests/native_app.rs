mod support;

use std::{
    future::ready,
    sync::{Arc, Mutex},
};

use nsh_core::platform::{HttpBody, HttpRequest};
use nsh_firebase_auth::{Auth, GithubAuthProvider, MemoryStore, VerifyPhoneOptions};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, host::HostCallFuture,
    initialize_app, lock, set_default_host,
};
use nsh_testing::{StubNetwork, StubResponse, StubRoute};
use serde_json::{Value as JsonValue, json};

const V1: &str = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const KEY: &str = "?key=demo-nsh-fake-api-key";
const APPLE_APP: &str = "1:123456789012:ios:abc123def456";
const REQUEST_URI: &str =
    "https://demo-nsh.firebaseapp.com/__/auth/handler?providerId=github.com&code=fake";

type Calls = Arc<Mutex<Vec<(String, JsonValue)>>>;

static TURN: Mutex<()> = Mutex::new(());

struct Host(Calls);

impl FirebaseHost for Host {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        lock(&self.0).push((name.to_owned(), args));
        let reply = match name {
            "firebase.auth.providerSignIn" => {
                Ok(json!({ "requestUri": REQUEST_URI, "sessionId": "fake-session" }))
            }
            "firebase.auth.verifyPhone" => Ok(json!({ "verificationId": "fake-verification" })),
            _ => Err(FirebaseError::new("core/unavailable", "not answered here")),
        };
        Box::pin(ready(reply))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            features: vec!["session".to_owned(), "phone-auth".to_owned()],
            application_id: Some("dev.nsh.demo".to_owned()),
            configured: true,
            ..Capabilities::default()
        })
    }
}

fn recorded(log: &Arc<Mutex<Vec<String>>>, reply: JsonValue) -> StubRoute {
    let log = Arc::clone(log);
    StubRoute::Handler(Arc::new(move |request: HttpRequest, channel| {
        if let HttpBody::Bytes(bytes) = &request.body {
            lock(&log).push(String::from_utf8_lossy(bytes).into_owned());
        }
        let mut response = StubResponse::default();
        response.status = 200;
        response.body = reply.to_string().into_bytes();
        channel.send(response);
    }))
}

fn run(scenario: support::Scenario) -> (JsonValue, Vec<(String, JsonValue)>, Vec<String>) {
    let _turn = lock(&TURN);
    let calls = Calls::default();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let routes = vec![
        (
            format!("POST {V1}/accounts:signInWithIdp{KEY}"),
            recorded(
                &bodies,
                json!({ "idToken": "id-token", "refreshToken": "refresh", "expiresIn": "3600",
                        "localId": "uid-provider", "providerId": "github.com" }),
            ),
        ),
        (
            format!("POST {V1}/accounts:lookup{KEY}"),
            recorded(
                &Arc::default(),
                json!({ "users": [{ "localId": "uid-provider" }] }),
            ),
        ),
    ];
    set_default_host(Some(Arc::new(Host(calls.clone())) as Arc<dyn FirebaseHost>));
    let outcome = support::start(scenario, Arc::new(StubNetwork::new(routes)), true).outcome();
    set_default_host(None);
    let calls = lock(&calls).clone();
    let bodies = lock(&bodies).clone();
    (outcome, calls, bodies)
}

#[test]
fn a_provider_without_a_sheet_signs_in_through_the_browser() {
    let (outcome, calls, bodies) = run(|| {
        Box::pin(async {
            let options = FirebaseOptions {
                app_id: APPLE_APP.to_owned(),
                ..FirebaseOptions::demo()
            };
            let app = initialize_app(options, "browser-provider").unwrap();
            let auth = Auth::new(app, Arc::new(MemoryStore::new()));
            let provider = GithubAuthProvider::provider().add_scope("read:user");
            let signed_in = auth.sign_in_with_provider(&provider).await?;
            Ok(json!(signed_in.user.uid))
        })
    });
    assert_eq!(outcome, json!("uid-provider"));
    let (name, args) = &calls[0];
    assert_eq!(name, "firebase.auth.providerSignIn");
    assert_eq!(args["providerId"], "github.com");
    assert_eq!(args["apiKey"], "demo-nsh-fake-api-key");
    assert_eq!(args["appId"], APPLE_APP);
    assert_eq!(args["bundleId"], "dev.nsh.demo");
    assert_eq!(args["authDomain"], "demo-nsh.firebaseapp.com");
    assert_eq!(args["scopes"], json!(["read:user"]));
    assert_eq!(args["emulator"], "127.0.0.1:19099");
    let body: JsonValue = serde_json::from_str(&bodies[0]).unwrap();
    assert_eq!(body["requestUri"], REQUEST_URI);
    assert_eq!(body["sessionId"], "fake-session");
}

#[test]
fn phone_verification_runs_on_the_app_of_the_auth_that_asked() {
    let (outcome, calls, _) = run(|| {
        Box::pin(async {
            let options = FirebaseOptions {
                api_key: "fake-key".to_owned(),
                app_id: APPLE_APP.to_owned(),
                project_id: "demo-nsh".to_owned(),
                ..FirebaseOptions::default()
            };
            let app = initialize_app(options, "second-app").unwrap();
            let auth = Auth::new(app, Arc::new(MemoryStore::new()));
            auth.verify_phone_number("+15555550100", VerifyPhoneOptions::default(), None, |_| {})
                .await?;
            Ok(json!("sent"))
        })
    });
    assert_eq!(outcome, json!("sent"));
    let (name, args) = &calls[0];
    assert_eq!(name, "firebase.auth.verifyPhone");
    assert_eq!(args["app"], "second-app");
}
