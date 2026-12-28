use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_core::platform::{HttpBody, HttpRequest};
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_auth::{
    Auth, FederatedAuthProvider, GoogleAuthProvider, UserCredential, get_auth,
    modular::sign_in_with_email_and_password,
};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, FirebaseOptions, app::DEFAULT_APP, delete_app,
    get_app, host::HostCallFuture, initialize_app, lock, set_default_host,
};
use nsh_testing::{Headless, StubNetwork, StubReply, StubResponse, StubRoute};
use serde_json::{Value as JsonValue, json};

const PAGE: &str = "https://app.example.test/start?tab=1";
const CALLBACK: &str = "https://app.example.test/__/nsh-firebase/callback";
const RETURNED: &str = "https://app.example.test/__/nsh-firebase/callback?state=s1&code=c1";
const AUTH_URI: &str = "https://accounts.google.test/o/oauth2/auth?client_id=fake";
const V1: &str = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const KEY: &str = "?key=demo-nsh-fake-api-key";
const CAPABILITIES: &str = r#"{ "network": { "hosts": ["*"] }, "host": true }"#;

type Outcome = Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>>>>;
type Scenario = fn() -> Outcome;
type Log = Arc<Mutex<Vec<(String, String)>>>;

static SCENARIO: Mutex<Option<Scenario>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());

mod page {
    use nsh_core::{element::IntoElement, prelude::*};
    use nsh_firebase_core::lock;

    #[component]
    pub fn ScenarioPage() -> impl IntoElement {
        let run = lock(&super::SCENARIO).take().expect("a scenario to run");
        let line = signal("running".to_owned());
        spawn(async move {
            line.set(match run().await {
                Ok(value) => format!("done {value}"),
                Err(error) => format!("failed {error}"),
            });
        });
        view().flex_1().child(text(move || line.get()))
    }
}

struct PageHost {
    open_session: Result<JsonValue, String>,
    calls: Mutex<Vec<(String, JsonValue)>>,
}

impl FirebaseHost for PageHost {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        lock(&self.calls).push((name.to_owned(), args));
        let answer = match &self.open_session {
            Ok(reply) => Ok(reply.clone()),
            Err(coded) => Err(FirebaseError::from_host_code("ERR", coded.clone())),
        };
        Box::pin(std::future::ready(answer))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            platform: "web".to_owned(),
            features: vec!["session".to_owned(), "recaptcha".to_owned()],
            configured: true,
            ..Capabilities::default()
        })
    }
}

fn answers(log: &Log, route: &str, body: JsonValue) -> (String, StubRoute) {
    let log = Arc::clone(log);
    let handler = move |request: HttpRequest, reply: StubReply| {
        let sent = match &request.body {
            HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        };
        lock(&log).push((request.url.clone(), sent));
        let mut response = StubResponse::default();
        response.status = 200;
        response.body = body.to_string().into_bytes();
        reply.send(response);
    };
    (
        format!("POST {V1}/{route}{KEY}"),
        StubRoute::Handler(Arc::new(handler)),
    )
}

const V2: &str = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v2";

fn enforced_password(log: &Log) -> (String, StubRoute) {
    let log = Arc::clone(log);
    let handler = move |request: HttpRequest, reply: StubReply| {
        let sent = match &request.body {
            HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        };
        let proven = sent.contains("captchaResponse");
        lock(&log).push((request.url.clone(), sent));
        let mut response = StubResponse::default();
        response.status = if proven { 200 } else { 400 };
        response.body = if proven {
            json!({
                "idToken": "id-token-anon",
                "refreshToken": "refresh-0",
                "expiresIn": "3600",
                "localId": "uid-google",
            })
        } else {
            json!({ "error": { "code": 400, "message": "MISSING_RECAPTCHA_TOKEN" } })
        }
        .to_string()
        .into_bytes();
        reply.send(response);
    };
    (
        format!("POST {V1}/accounts:signInWithPassword{KEY}"),
        StubRoute::Handler(Arc::new(handler)),
    )
}

fn recaptcha_config() -> (String, StubRoute) {
    let handler = |_: HttpRequest, reply: StubReply| {
        let mut response = StubResponse::default();
        response.status = 200;
        response.body = json!({
            "recaptchaKey": "projects/1/keys/enterprise-key",
            "recaptchaEnforcementState": [
                { "provider": "EMAIL_PASSWORD_PROVIDER", "enforcementState": "ENFORCE" },
            ],
        })
        .to_string()
        .into_bytes();
        reply.send(response);
    };
    (
        format!(
            "GET {V2}/recaptchaConfig{KEY}&clientType=CLIENT_TYPE_WEB&version=RECAPTCHA_ENTERPRISE"
        ),
        StubRoute::Handler(Arc::new(handler)),
    )
}

fn routes(log: &Log) -> Vec<(String, StubRoute)> {
    vec![
        enforced_password(log),
        recaptcha_config(),
        answers(
            log,
            "accounts:createAuthUri",
            json!({ "authUri": AUTH_URI, "sessionId": "session-1", "providerId": "google.com" }),
        ),
        answers(
            log,
            "accounts:signInWithIdp",
            json!({
                "idToken": "id-token-google",
                "refreshToken": "refresh-1",
                "expiresIn": "3600",
                "localId": "uid-google",
                "providerId": "google.com",
                "oauthIdToken": "google-id-token",
                "email": "popup@demo-nsh.test",
            }),
        ),
        answers(
            log,
            "accounts:signUp",
            json!({
                "idToken": "id-token-anon",
                "refreshToken": "refresh-0",
                "expiresIn": "3600",
                "localId": "uid-google",
            }),
        ),
        answers(
            log,
            "accounts:lookup",
            json!({ "users": [{ "localId": "uid-google", "email": "popup@demo-nsh.test" }] }),
        ),
    ]
}

struct Run {
    outcome: JsonValue,
    log: Log,
    host_calls: Vec<(String, JsonValue)>,
}

impl Run {
    fn sent(&self, part: &str) -> Vec<JsonValue> {
        lock(&self.log)
            .iter()
            .filter(|(url, _)| url.contains(part))
            .map(|(_, body)| serde_json::from_str(body).unwrap())
            .collect()
    }
}

fn run(scenario: Scenario, open_session: Option<Result<JsonValue, String>>) -> Run {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let host = open_session.map(|open_session| {
        Arc::new(PageHost {
            open_session,
            calls: Mutex::new(Vec::new()),
        })
    });
    set_default_host(host.clone().map(|host| host as Arc<dyn FirebaseHost>));
    *lock(&SCENARIO) = Some(scenario);
    let log = Log::default();
    let root = Root::of::<page::ScenarioPage>().capabilities_json(CAPABILITIES);
    let mut config = EngineConfig::new(root);
    config.network = Some(Arc::new(StubNetwork::new(routes(&log))));
    let mut app = Headless::start_at_page(config, PAGE).unwrap();
    app.first_render().unwrap();
    app.wait_for_within("text:/^(done|failed) /", Duration::from_secs(30))
        .unwrap();
    let texts = app.screen().texts();
    let line = texts
        .iter()
        .find(|text| text.starts_with("done ") || text.starts_with("failed "))
        .unwrap();
    let outcome = match line.strip_prefix("done ") {
        Some(value) => serde_json::from_str(value).unwrap(),
        None => panic!("{line}"),
    };
    set_default_host(None);
    let host_calls = host
        .map(|host| lock(&host.calls).clone())
        .unwrap_or_default();
    Run {
        outcome,
        log,
        host_calls,
    }
}

fn fresh_auth() -> Auth {
    if let Ok(app) = get_app(DEFAULT_APP) {
        delete_app(&app);
    }
    get_auth(&initialize_app(FirebaseOptions::demo(), DEFAULT_APP).unwrap())
}

fn google() -> FederatedAuthProvider {
    GoogleAuthProvider::provider()
        .add_scope("email")
        .set_custom_parameters(BTreeMap::from([(
            "prompt".to_owned(),
            "select_account".to_owned(),
        )]))
}

fn shape(result: &UserCredential) -> JsonValue {
    json!({
        "uid": result.user.uid,
        "operation": result.operation_type.as_str(),
        "provider": result.provider_id,
    })
}

fn returns() -> Option<Result<JsonValue, String>> {
    Some(Ok(json!({ "url": RETURNED })))
}

fn refuses(code: &str, message: &str) -> Option<Result<JsonValue, String>> {
    Some(Err(format!(
        "nshfb2:{}",
        json!({ "code": code, "message": message })
    )))
}

fn refused() -> Outcome {
    Box::pin(async {
        Ok(match fresh_auth().sign_in_with_provider(&google()).await {
            Ok(_) => json!("resolved"),
            Err(error) => json!(error.code),
        })
    })
}

fn signed_in() -> JsonValue {
    json!({ "uid": "uid-google", "operation": "signIn", "provider": "google.com" })
}

#[test]
fn a_popup_asks_for_an_auth_uri_on_the_page_origin_and_signs_in_with_what_the_window_returned() {
    let run = run(
        || {
            Box::pin(async {
                let result = fresh_auth().sign_in_with_provider(&google()).await?;
                Ok(shape(&result))
            })
        },
        returns(),
    );
    assert_eq!(run.outcome, signed_in());
    assert_eq!(
        run.sent("accounts:createAuthUri"),
        vec![json!({
            "providerId": "google.com",
            "continueUri": CALLBACK,
            "oauthScope": "email",
            "customParameter": { "prompt": "select_account" },
        })]
    );
    let sessions: Vec<_> = run
        .host_calls
        .iter()
        .filter(|(name, _)| name == "firebase.auth.openSession")
        .collect();
    assert_eq!(
        sessions,
        vec![&(
            "firebase.auth.openSession".to_owned(),
            json!({ "url": AUTH_URI, "callbackScheme": CALLBACK })
        )]
    );
    assert_eq!(
        run.sent("accounts:signInWithIdp"),
        vec![json!({
            "requestUri": RETURNED,
            "sessionId": "session-1",
            "returnIdpCredential": true,
            "returnSecureToken": true,
        })]
    );
}

#[test]
fn a_link_sends_the_signed_in_users_token_with_the_returned_url() {
    let run = run(
        || {
            Box::pin(async {
                let auth = fresh_auth();
                let user = auth.sign_in_anonymously().await?;
                Ok(shape(&auth.link_with_provider(&user, &google()).await?))
            })
        },
        returns(),
    );
    assert_eq!(
        run.outcome,
        json!({ "uid": "uid-google", "operation": "link", "provider": "google.com" })
    );
    assert_eq!(
        run.sent("accounts:signInWithIdp"),
        vec![json!({
            "requestUri": RETURNED,
            "sessionId": "session-1",
            "returnIdpCredential": true,
            "returnSecureToken": true,
            "idToken": "id-token-anon",
        })]
    );
}

#[test]
fn a_reauthentication_never_creates_an_account() {
    let run = run(
        || {
            Box::pin(async {
                let auth = fresh_auth();
                let signed_in = auth.sign_in_with_provider(&google()).await?;
                let again = auth
                    .reauthenticate_with_provider(&signed_in.user, &google())
                    .await?;
                Ok(shape(&again))
            })
        },
        returns(),
    );
    assert_eq!(
        run.outcome,
        json!({ "uid": "uid-google", "operation": "reauthenticate", "provider": "google.com" })
    );
    assert_eq!(
        run.sent("accounts:signInWithIdp")[1],
        json!({
            "requestUri": RETURNED,
            "sessionId": "session-1",
            "returnIdpCredential": true,
            "returnSecureToken": true,
            "autoCreate": false,
        })
    );
}

#[test]
fn a_closed_window_is_cancelled_and_posts_nothing_to_sign_in_with_idp() {
    let run = run(
        refused,
        refuses("core/cancelled", "the sign-in window was closed"),
    );
    assert_eq!(run.outcome, json!("core/cancelled"));
    assert!(run.sent("accounts:signInWithIdp").is_empty());
}

#[test]
fn a_blocked_window_is_popup_blocked() {
    let run = run(
        refused,
        refuses(
            "auth/popup-blocked",
            "the browser blocked the sign-in window",
        ),
    );
    assert_eq!(run.outcome, json!("auth/popup-blocked"));
}

#[test]
fn without_the_page_host_a_popup_is_unavailable() {
    let run = run(refused, None);
    assert_eq!(run.outcome, json!("core/unavailable"));
    assert!(run.sent("accounts:signInWithIdp").is_empty());
}

#[test]
fn an_enforced_password_sign_in_sends_a_recaptcha_enterprise_token() {
    let run = run(
        || {
            Box::pin(async {
                let auth = fresh_auth();
                auth.initialize_recaptcha_config().await?;
                auth.set_tenant_id(None);
                sign_in_with_email_and_password(&auth, "a@demo-nsh.test", "password-1").await?;
                sign_in_with_email_and_password(&auth, "a@demo-nsh.test", "password-1").await?;
                Ok(json!("signed in"))
            })
        },
        Some(Ok(json!({ "token": "proof" }))),
    );
    assert_eq!(run.outcome, json!("signed in"));
    let sent = run.sent("accounts:signInWithPassword");
    let proofs: Vec<_> = sent
        .iter()
        .map(|body| body["captchaResponse"].as_str())
        .collect();
    assert_eq!(proofs, [None, Some("proof"), Some("proof")]);
    assert_eq!(sent[1]["clientType"], "CLIENT_TYPE_WEB");
    assert_eq!(sent[1]["recaptchaVersion"], "RECAPTCHA_ENTERPRISE");
    let asked = run
        .host_calls
        .iter()
        .find(|(name, _)| name == "firebase.auth.recaptcha")
        .unwrap();
    assert_eq!(
        asked.1,
        json!({
            "siteKey": "enterprise-key",
            "action": "signInWithPassword",
            "enterprise": true,
        })
    );
}
