use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use nsh_core::JsonValue;
use nsh_core::element::IntoElement;
use nsh_core::platform::{HttpBody, HttpRequest};
use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::FirebaseOptions;
use nsh_firebase_core::host::{FirebaseHost, PureHost};
use nsh_firebase_core::initialize_app;
use nsh_firebase_installations::{
    Installations, KeyValueStore, MemoryStore, get_installations, is_valid_fid,
};
use nsh_testing::{Headless, StubNetwork, StubResponse, StubRoute};
use serde_json::json;

const T0_SECS: u64 = 1_767_258_000;
const T0_MS: u64 = T0_SECS * 1000;
const REGISTER_URL: &str =
    "https://firebaseinstallations.googleapis.com/v1/projects/demo-nsh/installations";
const TOKEN_GLOB: &str = "POST https://firebaseinstallations.googleapis.com/v1/projects/demo-nsh/installations/*/authTokens:generate";
const REFRESHED_EXPIRES_MS: u64 = T0_MS + 604_800_000 - 3_600_000 + 604_800_000;
const STORE_KEY: &str = "nsh.firebase.installations.inst-ui";
const DENIED_BODY: &str = r#"{"error":{"code":403,"message":"Firebase Installations service is disabled for this project","status":"PERMISSION_DENIED"}}"#;
const BACKEND_BODY: &str = r#"{"error":{"code":500,"message":"backend"}}"#;

fn t0() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(T0_SECS)
}

fn reply(status: u16, body: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    response
}

fn failing(message: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.error = Some(message.to_owned());
    response
}

#[derive(Clone)]
struct Sent {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

type RequestLog = Arc<Mutex<Vec<Sent>>>;

fn snapshot(log: &RequestLog, request: &HttpRequest) {
    let body = match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        HttpBody::Shared(data) => String::from_utf8_lossy(data.bytes()).into_owned(),
        HttpBody::Empty => String::new(),
        HttpBody::Stream => "<stream>".to_owned(),
    };
    log.lock().expect("request log").push(Sent {
        method: request.method.clone(),
        url: request.url.clone(),
        headers: request.headers.clone(),
        body,
    });
}

fn requests(log: &RequestLog) -> Vec<Sent> {
    log.lock().expect("request log").clone()
}

fn header_of(sent: &Sent, name: &str) -> String {
    sent.headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn refusal_route(log: &RequestLog) -> StubRoute {
    let log = Arc::clone(log);
    StubRoute::Handler(Arc::new(move |request: HttpRequest, reply_channel| {
        snapshot(&log, &request);
        reply_channel.send(reply(403, DENIED_BODY));
    }))
}

fn register_route(log: &RequestLog) -> StubRoute {
    let log = Arc::clone(log);
    StubRoute::Handler(Arc::new(move |request: HttpRequest, reply_channel| {
        snapshot(&log, &request);
        let fid = serde_json::from_str::<JsonValue>(&request_body(&request))
            .ok()
            .and_then(|body| {
                body.get("fid")
                    .and_then(JsonValue::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let reply_body = json!({
            "name": format!("projects/demo-nsh/installations/{fid}"),
            "fid": fid,
            "refreshToken": "refresh-token-1",
            "authToken": { "token": "auth-token-1", "expiresIn": "604800s" },
        });
        reply_channel.send(reply(200, &reply_body.to_string()));
    }))
}

fn token_route(log: &RequestLog, token: &str) -> StubRoute {
    let log = Arc::clone(log);
    let token = token.to_owned();
    StubRoute::Handler(Arc::new(move |request: HttpRequest, reply_channel| {
        snapshot(&log, &request);
        let reply_body = json!({ "token": token, "expiresIn": "604800s" });
        reply_channel.send(reply(200, &reply_body.to_string()));
    }))
}

fn request_body(request: &HttpRequest) -> String {
    match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        HttpBody::Shared(data) => String::from_utf8_lossy(data.bytes()).into_owned(),
        HttpBody::Empty => String::new(),
        HttpBody::Stream => "<stream>".to_owned(),
    }
}

fn start(root: Root, network: StubNetwork) -> Headless {
    let mut config = EngineConfig::new(root);
    config.clock = Clock::manual(t0());
    config.network = Some(Arc::new(network));
    Headless::start(config).unwrap()
}

#[component]
fn InstallationsApp() -> impl IntoElement {
    let app = initialize_app(FirebaseOptions::demo(), "inst-ui").unwrap();
    let store: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
    let host: Arc<dyn FirebaseHost> = Arc::new(PureHost);
    let installations = Arc::new(Installations::new(
        Arc::clone(&app),
        Arc::clone(&store),
        host,
    ));
    let line = signal(String::new());
    let restored = signal("restored: never".to_owned());

    let get_id = {
        let (installations, line) = (Arc::clone(&installations), line);
        move || {
            let (installations, line) = (Arc::clone(&installations), line);
            spawn(async move {
                let text = match installations.get_id().await {
                    Ok(fid) => format!("id: {fid}"),
                    Err(error) => format!("id: {error}"),
                };
                line.set(text);
            });
        }
    };
    let get_token = {
        let (installations, line) = (Arc::clone(&installations), line);
        move || {
            let (installations, line) = (Arc::clone(&installations), line);
            spawn(async move {
                let text = match installations.get_token(false).await {
                    Ok(token) => format!("token: {token}"),
                    Err(error) => format!("token: {error}"),
                };
                line.set(text);
            });
        }
    };
    let force_refresh = {
        let (installations, line) = (Arc::clone(&installations), line);
        move || {
            let (installations, line) = (Arc::clone(&installations), line);
            spawn(async move {
                let text = match installations.get_token(true).await {
                    Ok(token) => format!("refresh: {token}"),
                    Err(error) => format!("refresh: {error}"),
                };
                line.set(text);
            });
        }
    };
    let due = {
        let (installations, line) = (Arc::clone(&installations), line);
        move || line.set(format!("due: {}", installations.token_due()))
    };
    let expires = {
        let (installations, line) = (Arc::clone(&installations), line);
        move || {
            line.set(match installations.token_expires_at_ms() {
                Some(at) => format!("expires: {at}"),
                None => "expires: none".to_owned(),
            })
        }
    };
    let reinstall = {
        let (app, store, restored) = (app, Arc::clone(&store), restored);
        move || {
            let host: Arc<dyn FirebaseHost> = Arc::new(PureHost);
            let second = Installations::new(Arc::clone(&app), Arc::clone(&store), host);
            restored.set(format!(
                "restored: fid={} refresh={}",
                second.id().as_deref().unwrap_or("none"),
                second.refresh_token().as_deref().unwrap_or("none"),
            ));
        }
    };

    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(text(move || restored.get()))
        .child(
            view()
                .test_id("get-id")
                .on_press(get_id)
                .child(text("get id")),
        )
        .child(
            view()
                .test_id("get-token")
                .on_press(get_token)
                .child(text("get token")),
        )
        .child(
            view()
                .test_id("force")
                .on_press(force_refresh)
                .child(text("force")),
        )
        .child(view().test_id("due").on_press(due).child(text("due?")))
        .child(
            view()
                .test_id("expires")
                .on_press(expires)
                .child(text("expires")),
        )
        .child(
            view()
                .test_id("reinstall")
                .on_press(reinstall)
                .child(text("reinstall")),
        )
}

static RESTORE_STORE: OnceLock<Arc<MemoryStore>> = OnceLock::new();

#[component]
fn RestoreApp() -> impl IntoElement {
    let store = RESTORE_STORE.get().expect("seeded store").clone();
    let app = initialize_app(FirebaseOptions::demo(), "inst-ui").unwrap();
    let host: Arc<dyn FirebaseHost> = Arc::new(PureHost);
    let installations = Arc::new(Installations::new(app, store, host));
    let ready = Arc::clone(&installations);
    let line = Arc::clone(&installations);
    view()
        .flex_1()
        .gap_1()
        .child(text(move || format!("ready: {}", ready.restore_ready())))
        .child(text(move || {
            format!(
                "restored: fid={} refresh={}",
                line.id().as_deref().unwrap_or("none"),
                line.refresh_token().as_deref().unwrap_or("none"),
            )
        }))
}

#[test]
fn register_persists_and_get_token_serves_the_cached_token_until_it_is_due() {
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let network = StubNetwork::new([
        (format!("POST {REGISTER_URL}"), register_route(&log)),
        (TOKEN_GLOB.to_owned(), token_route(&log, "auth-token-2")),
    ]);
    let mut app = start(Root::of::<InstallationsApp>(), network);
    app.first_render().unwrap();
    assert!(app.shows("restored: never"));

    app.press("id:get-id").unwrap();
    app.wait_for("text:/^id: [cdef][A-Za-z0-9_-]{21}/").unwrap();
    let sent = requests(&log);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, "POST");
    assert_eq!(sent[0].url, REGISTER_URL);
    assert_eq!(
        header_of(&sent[0], "x-goog-api-key"),
        "demo-nsh-fake-api-key"
    );
    assert_eq!(header_of(&sent[0], "Content-Type"), "application/json");
    assert_eq!(header_of(&sent[0], "Accept"), "application/json");
    let body: JsonValue = serde_json::from_str(&sent[0].body).unwrap();
    let fid = body["fid"].as_str().unwrap().to_owned();
    assert!(is_valid_fid(&fid), "{fid}");
    assert_eq!(body["authVersion"], json!("FIS_v2"));
    assert_eq!(body["appId"], json!("1:000000000000:web:demo-nsh"));
    assert_eq!(
        body["sdkVersion"],
        json!(concat!("w:", env!("CARGO_PKG_VERSION")))
    );

    app.press("id:reinstall").unwrap();
    app.wait_for(&format!("text:restored: fid={fid} refresh=refresh-token-1"))
        .unwrap();

    app.press("id:get-token").unwrap();
    app.wait_for("text:token: auth-token-1").unwrap();
    assert_eq!(requests(&log).len(), 1);
    app.press("id:expires").unwrap();
    app.wait_for(&format!("text:expires: {}", T0_MS + 604_800_000))
        .unwrap();

    app.press("id:due").unwrap();
    app.wait_for("text:due: false").unwrap();
    app.set_system_time(t0() + Duration::from_millis(604_800_000 - 3_600_000))
        .unwrap();
    app.press("id:due").unwrap();
    app.wait_for("text:due: true").unwrap();

    app.press("id:get-token").unwrap();
    app.wait_for("text:token: auth-token-2").unwrap();
    let sent = requests(&log);
    assert_eq!(sent.len(), 2);
    assert!(
        sent[1]
            .url
            .starts_with(&format!("{REGISTER_URL}/{fid}/authTokens:generate"))
    );
    assert_eq!(
        header_of(&sent[1], "Authorization"),
        "FIS_v2 refresh-token-1"
    );
    assert_eq!(
        serde_json::from_str::<JsonValue>(&sent[1].body).unwrap(),
        json!({ "installation": { "sdkVersion": concat!("w:", env!("CARGO_PKG_VERSION")), "appId": "1:000000000000:web:demo-nsh" } })
    );
    app.press("id:expires").unwrap();
    app.wait_for(&format!("text:expires: {REFRESHED_EXPIRES_MS}"))
        .unwrap();
}

#[test]
fn a_force_refresh_skips_the_cache_but_a_plain_get_token_keeps_it() {
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let network = StubNetwork::new([
        (format!("POST {REGISTER_URL}"), register_route(&log)),
        (TOKEN_GLOB.to_owned(), token_route(&log, "auth-token-gen-1")),
    ]);
    let mut app = start(Root::of::<InstallationsApp>(), network);
    app.first_render().unwrap();

    app.press("id:force").unwrap();
    app.wait_for("text:refresh: auth-token-gen-1").unwrap();
    let sent = requests(&log);
    assert_eq!(sent.len(), 2);

    app.press("id:get-token").unwrap();
    app.wait_for("text:token: auth-token-gen-1").unwrap();
    assert_eq!(requests(&log).len(), 2);
}

#[test]
fn a_fake_project_refusal_maps_to_a_clear_request_failed_and_persists_nothing() {
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let network = StubNetwork::new([(format!("POST {REGISTER_URL}"), refusal_route(&log))]);
    let mut app = start(Root::of::<InstallationsApp>(), network);
    app.first_render().unwrap();
    app.press("id:get-id").unwrap();
    app.wait_for(
        "text:id: installations/request-failed: Create Installation request failed with error \
         \"403 PERMISSION_DENIED: Firebase Installations service is disabled for this project\"",
    )
    .unwrap();
    assert_eq!(requests(&log).len(), 1);
    app.press("id:reinstall").unwrap();
    app.wait_for("text:restored: fid=none refresh=none")
        .unwrap();
}

#[test]
fn a_server_failure_maps_to_internal_error() {
    let network = StubNetwork::new([(format!("POST {REGISTER_URL}"), reply(500, BACKEND_BODY))]);
    let mut app = start(Root::of::<InstallationsApp>(), network);
    app.first_render().unwrap();
    app.press("id:get-id").unwrap();
    app.wait_for(
        "text:id: installations/internal-error: the installations server failed (HTTP 500)",
    )
    .unwrap();
}

#[test]
fn a_transport_failure_keeps_the_core_network_code() {
    let network = StubNetwork::new([(
        format!("POST {REGISTER_URL}"),
        failing("the connection was reset"),
    )]);
    let mut app = start(Root::of::<InstallationsApp>(), network);
    app.first_render().unwrap();
    app.press("id:get-id").unwrap();
    app.wait_for("text:id: core/network: the connection was reset")
        .unwrap();
}

#[test]
fn a_fresh_installations_restores_the_record_another_tier_wrote() {
    RESTORE_STORE
        .set(Arc::new(MemoryStore::seeded([(
            STORE_KEY.to_owned(),
            r#"{"v":1,"fid":"c0123456789abcdef-_xyz","refreshToken":"stored-refresh"}"#.to_owned(),
        )])))
        .ok();
    let mut app = start(
        Root::of::<RestoreApp>(),
        StubNetwork::new(Vec::<(String, StubResponse)>::new()),
    );
    app.first_render().unwrap();
    assert!(app.shows("ready: true"));
    app.wait_for("text:restored: fid=c0123456789abcdef-_xyz refresh=stored-refresh")
        .unwrap();
}

fn seeded(app: &str) -> Arc<MemoryStore> {
    Arc::new(MemoryStore::seeded([(
        format!("nsh.firebase.installations.{app}"),
        r#"{"v":1,"fid":"c0123456789abcdef-_xyz","refreshToken":"stored-refresh"}"#.to_owned(),
    )]))
}

fn pure(app: &str, store: Arc<MemoryStore>) -> Arc<Installations> {
    let app = initialize_app(FirebaseOptions::demo(), app).unwrap();
    Arc::new(Installations::new(app, store, Arc::new(PureHost)))
}

fn status_route(log: &RequestLog, status: u16) -> StubRoute {
    let log = Arc::clone(log);
    StubRoute::Handler(Arc::new(move |request: HttpRequest, reply_channel| {
        snapshot(&log, &request);
        reply_channel.send(reply(status, DENIED_BODY));
    }))
}

macro_rules! scenario {
    ($test:ident, $component:ident, $routes:expr, $expected:expr, $sent:expr, $run:expr) => {
        #[component]
        fn $component() -> impl IntoElement {
            let line = signal(String::new());
            spawn(async move {
                let run = $run;
                line.set(run.await);
            });
            text(move || line.get())
        }

        #[test]
        fn $test() {
            let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
            let routes: fn(&RequestLog) -> Vec<(String, StubRoute)> = $routes;
            let mut app = start(Root::of::<$component>(), StubNetwork::new(routes(&log)));
            app.first_render().unwrap();
            app.wait_for(&format!("text:{}", $expected)).unwrap();
            let sent: Vec<String> = requests(&log).into_iter().map(|sent| sent.method).collect();
            let expected: &[&str] = &$sent;
            assert_eq!(sent, expected);
        }
    };
}

const FID: &str = "c0123456789abcdef-_xyz";

fn register_key() -> String {
    format!("POST {REGISTER_URL}")
}

fn delete_key() -> String {
    format!("DELETE {REGISTER_URL}/{FID}")
}

scenario!(
    calls_made_at_the_same_time_share_one_registration,
    Together,
    |log| vec![(register_key(), register_route(log))],
    "true auth-token-1 1",
    ["POST"],
    async {
        let installations = pure("inst-together", Arc::new(MemoryStore::new()));
        let heard = Rc::new(RefCell::new(0));
        let sink = Rc::clone(&heard);
        let _listening = installations.on_id_change(move |_| *sink.borrow_mut() += 1);
        let (first, second, token) = tokio::join!(
            installations.get_id(),
            installations.get_id(),
            installations.get_token(false),
        );
        format!("{} {} {}", first == second, token.unwrap(), heard.borrow())
    }
);

scenario!(
    refreshes_made_at_the_same_time_share_one_request,
    Refreshes,
    |log| vec![(TOKEN_GLOB.to_owned(), token_route(log, "auth-token-2"))],
    "auth-token-2 auth-token-2",
    ["POST"],
    async {
        let installations = pure("inst-refreshes", seeded("inst-refreshes"));
        let (first, second) = tokio::join!(
            installations.get_token(true),
            installations.get_token(false)
        );
        format!("{} {}", first.unwrap(), second.unwrap())
    }
);

scenario!(
    a_failed_registration_fails_every_waiter_once,
    FailedTogether,
    |log| vec![(register_key(), status_route(log, 403))],
    "installations/request-failed installations/request-failed",
    ["POST"],
    async {
        let installations = pure("inst-failed", Arc::new(MemoryStore::new()));
        let (first, second) = tokio::join!(installations.get_id(), installations.get_id());
        format!("{} {}", first.unwrap_err().code, second.unwrap_err().code)
    }
);

scenario!(
    a_delete_removes_the_installation_from_the_service_and_the_store,
    Deleted,
    |log| vec![(delete_key(), status_route(log, 404))],
    "Ok(()) None None",
    ["DELETE"],
    async {
        let store = seeded("inst-deleted");
        let installations = pure("inst-deleted", Arc::clone(&store));
        let result = installations.delete().await;
        let kept = store.get("nsh.firebase.installations.inst-deleted");
        format!("{result:?} {:?} {kept:?}", installations.id())
    }
);

scenario!(
    a_delete_the_service_refuses_keeps_the_installation,
    Refused,
    |log| vec![(delete_key(), status_route(log, 403))],
    "installations/request-failed true",
    ["DELETE"],
    async {
        let installations = pure("inst-refused", seeded("inst-refused"));
        let error = installations.delete().await.unwrap_err();
        format!("{} {}", error.code, installations.id().is_some())
    }
);

scenario!(
    an_installation_that_is_still_registering_is_not_deleted,
    Registering,
    |log| vec![(register_key(), register_route(log))],
    "installations/delete-pending-registration true",
    ["POST"],
    async {
        let installations = pure("inst-registering", Arc::new(MemoryStore::new()));
        let (id, deleted) = tokio::join!(installations.get_id(), installations.delete());
        format!("{} {}", deleted.unwrap_err().code, id.is_ok())
    }
);

scenario!(
    a_token_the_service_no_longer_knows_starts_a_new_installation,
    Renewed,
    |log| vec![
        (register_key(), register_route(log)),
        (TOKEN_GLOB.to_owned(), status_route(log, 401)),
    ],
    "auth-token-1 true",
    ["POST", "POST"],
    async {
        let installations = pure("inst-renewed", seeded("inst-renewed"));
        let token = installations.get_token(false).await.unwrap();
        format!("{token} {}", installations.id().as_deref() != Some(FID))
    }
);

scenario!(
    a_server_failure_is_tried_once_more,
    Retried,
    |log| vec![(register_key(), status_route(log, 503))],
    "installations/internal-error",
    ["POST", "POST"],
    async {
        let installations = pure("inst-retried", Arc::new(MemoryStore::new()));
        installations.get_id().await.unwrap_err().code
    }
);

scenario!(
    the_shared_installations_keeps_its_record_in_the_apps_storage,
    Shared,
    |log| vec![(register_key(), register_route(log))],
    "true",
    ["POST"],
    async {
        let app = initialize_app(FirebaseOptions::demo(), "inst-shared").unwrap();
        let id = get_installations(&app).get_id().await.unwrap();
        let stored = nsh_core::storage::Storage::get_item("nsh.firebase.installations.inst-shared");
        stored
            .is_some_and(|stored| stored.contains(&id))
            .to_string()
    }
);
