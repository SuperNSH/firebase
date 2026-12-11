use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::{future::Future, pin::Pin};

use nsh_firebase_app_check::{
    AppCheck, AppCheckOptions, AppCheckProvider, AppCheckToken, Attestation, Clock, CustomProvider,
    CustomToken, Exchange, GetTokenOptions, KeyValueStore, ManualClock, MemoryStore,
    NATIVE_GET_TOKEN, NativeAppCheck, PlatformProvider, RecordingExchange,
};
use nsh_firebase_core::{
    AppCheckTokenRequest, FirebaseApp, FirebaseError, FirebaseHost, HostChannel, NativeHost,
    RequestHeaderOptions, delete_app, initialize_app,
};
use serde_json::{Value as JsonValue, json};

struct ScriptedChannel {
    calls: Mutex<Vec<(String, JsonValue)>>,
    reply: Mutex<Result<JsonValue, FirebaseError>>,
}

impl ScriptedChannel {
    fn answers_with(reply: Result<JsonValue, FirebaseError>) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            reply: Mutex::new(reply),
        }
    }

    fn calls(&self) -> Vec<(String, JsonValue)> {
        self.calls.lock().expect("scripted channel lock").clone()
    }
}

impl HostChannel for ScriptedChannel {
    fn call(
        &self,
        name: String,
        args: JsonValue,
    ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + Send>> {
        self.calls
            .lock()
            .expect("scripted channel lock")
            .push((name, args));
        let reply = self.reply.lock().expect("scripted channel lock").clone();
        Box::pin(async move { reply })
    }

    fn post(&self, _name: String, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }
}

fn app(name: &str) -> Arc<FirebaseApp> {
    initialize_app(nsh_firebase_core::FirebaseOptions::demo(), name).unwrap()
}

#[tokio::test]
async fn the_native_tier_routes_through_the_host_channel() {
    let channel = Arc::new(ScriptedChannel::answers_with(Ok(json!({
        "token": "host-tok-1",
    }))));
    let host: Arc<dyn FirebaseHost> = Arc::new(NativeHost::new(channel.clone()));
    let native = NativeAppCheck::new(host);
    let token = native.get_token(true).await.unwrap();
    assert_eq!(
        token,
        AppCheckToken {
            token: "host-tok-1".to_owned(),
            expires_at_ms: None,
        }
    );
    assert_eq!(
        channel.calls(),
        vec![(NATIVE_GET_TOKEN.to_owned(), json!({ "debug": true }))]
    );
}

#[tokio::test]
async fn a_host_failure_surfaces_with_its_native_code() {
    let channel = Arc::new(ScriptedChannel::answers_with(Err(
        FirebaseError::from_host_code(
            "ERR_NSH_HOST_ERROR",
            "App Check debug exchange failed: the fake project refuses",
        ),
    )));
    let host: Arc<dyn FirebaseHost> = Arc::new(NativeHost::new(channel.clone()));
    let error = NativeAppCheck::new(host).get_token(true).await.unwrap_err();
    assert_eq!(error.code, nsh_firebase_core::error::HOST_ERROR);
    assert_eq!(error.native_code.as_deref(), Some("ERR_NSH_HOST_ERROR"));
    assert!(error.message.contains("the fake project refuses"));
}

#[tokio::test]
async fn a_host_reply_without_a_token_is_a_clear_error() {
    let channel = Arc::new(ScriptedChannel::answers_with(Ok(json!({ "token": "" }))));
    let host: Arc<dyn FirebaseHost> = Arc::new(NativeHost::new(channel.clone()));
    let error = NativeAppCheck::new(host).get_token(true).await.unwrap_err();
    assert_eq!(error.code, nsh_firebase_app_check::INVALID_RESPONSE);
    assert!(error.message.contains("answered without a token"));
}

#[tokio::test]
async fn the_pure_exchange_runs_caches_and_refreshes_on_the_manual_clock() {
    let exchange = Arc::new(RecordingExchange::new());
    let clock = Arc::new(ManualClock::new(50_000));
    let store = Arc::new(MemoryStore::new());
    let client = AppCheck::with_parts(
        &app("app-check-it-pure"),
        Arc::clone(&exchange) as Arc<dyn Exchange>,
        Arc::clone(&clock) as Arc<dyn Clock>,
        Arc::clone(&store) as Arc<dyn nsh_firebase_app_check::KeyValueStore>,
        AppCheckOptions::debug("it-secret-1"),
    );
    exchange.answer(200, r#"{"token":"it-tok-1","ttl":"900s"}"#);
    let first = client.get_token(true).await.unwrap();
    assert_eq!(
        first,
        AppCheckToken {
            token: "it-tok-1".to_owned(),
            expires_at_ms: Some(950_000),
        }
    );
    client.get_token(true).await.unwrap();
    assert_eq!(exchange.requests().len(), 1);
    clock.advance(900_000);
    exchange.answer(200, r#"{"token":"it-tok-2","ttl":"900s"}"#);
    let second = client.get_token(true).await.unwrap();
    assert_eq!(second.token, "it-tok-2");
    assert_eq!(exchange.requests().len(), 2);
    let stored = store
        .get("nsh.firebase.app-check.demo-nsh.1:000000000000:web:demo-nsh")
        .expect("the refresh must persist the new record");
    assert!(stored.contains("\"token\":\"it-tok-2\""));
    assert!(stored.contains("\"expiresAtMs\":1850000"));
}

#[tokio::test]
async fn the_pure_tier_refuses_without_debug_and_without_a_token() {
    let exchange = Arc::new(RecordingExchange::new());
    let client = AppCheck::with_parts(
        &app("app-check-it-refuse"),
        Arc::clone(&exchange) as Arc<dyn Exchange>,
        Arc::new(ManualClock::new(0)),
        Arc::new(MemoryStore::new()),
        AppCheckOptions::debug("it-secret-1"),
    );
    let error = client.get_token(false).await.unwrap_err();
    assert_eq!(error.code, nsh_firebase_app_check::NEEDS_ATTESTATION);
    assert!(exchange.requests().is_empty());

    let client = AppCheck::with_parts(
        &app("app-check-it-empty"),
        Arc::clone(&exchange) as Arc<dyn Exchange>,
        Arc::new(ManualClock::new(0)),
        Arc::new(MemoryStore::new()),
        AppCheckOptions::debug(""),
    );
    let error = client.get_token(true).await.unwrap_err();
    assert_eq!(error.code, nsh_firebase_app_check::INVALID_ARGUMENT);
    assert!(exchange.requests().is_empty());
}

struct Bench {
    app: Arc<FirebaseApp>,
    client: AppCheck,
    exchange: Arc<RecordingExchange>,
    clock: Arc<ManualClock>,
}

fn bench(name: &str) -> Bench {
    bench_with(name, Arc::new(MemoryStore::new()))
}

fn bench_with(name: &str, store: Arc<dyn KeyValueStore>) -> Bench {
    let app = app(name);
    let exchange = Arc::new(RecordingExchange::new());
    let clock = Arc::new(ManualClock::new(1_000));
    let client = AppCheck::with_parts(
        &app,
        Arc::clone(&exchange) as Arc<dyn Exchange>,
        Arc::clone(&clock) as Arc<dyn Clock>,
        store,
        AppCheckOptions::debug(""),
    );
    Bench {
        app,
        client,
        exchange,
        clock,
    }
}

type Asked = Rc<RefCell<Vec<bool>>>;

fn counted() -> (AppCheckProvider, Asked) {
    let asked = Asked::default();
    let seen = Rc::clone(&asked);
    let provider = CustomProvider::new(move |limited_use| {
        seen.borrow_mut().push(limited_use);
        let token = format!("token-{}", seen.borrow().len());
        async move {
            tokio::task::yield_now().await;
            Ok(CustomToken {
                token,
                expire_time_millis: 60_000,
            })
        }
    });
    (AppCheckProvider::Custom(provider), asked)
}

const FORCED: GetTokenOptions = GetTokenOptions {
    debug: false,
    force_refresh: true,
};

async fn token_header(app: &FirebaseApp, limited_use: bool) -> Option<String> {
    let options = RequestHeaderOptions {
        limited_use_app_check: limited_use,
        ..RequestHeaderOptions::default()
    };
    let headers = app.request_headers(options).await.unwrap();
    headers
        .into_iter()
        .find(|(name, _)| name == "X-Firebase-AppCheck")
        .map(|(_, token)| token)
}

fn body_of(bench: &Bench) -> JsonValue {
    let requests = bench.exchange.requests();
    let nsh_core::platform::HttpBody::Bytes(body) = &requests.last().unwrap().body else {
        panic!("the exchange carries bytes");
    };
    serde_json::from_slice(body).unwrap()
}

#[test]
fn a_client_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<AppCheck>();
}

#[tokio::test]
async fn callers_share_one_request_in_flight() {
    let Bench { app, client, .. } = bench("app-check-flight");
    let (provider, asked) = counted();
    client.activate(&provider, None).await.unwrap();
    let (first, second, hub) = tokio::join!(
        client.get_token(false),
        client.get_token(false),
        app.app_check_token(AppCheckTokenRequest::default())
    );
    assert_eq!(first.unwrap().token, "token-1");
    assert_eq!(second.unwrap().token, "token-1");
    assert_eq!(hub.unwrap().as_deref(), Some("token-1"));
    let (first, second) =
        tokio::join!(client.get_token_with(FORCED), client.get_token_with(FORCED));
    assert_eq!(first.unwrap().token, "token-2");
    assert_eq!(second.unwrap().token, "token-2");
    assert_eq!(asked.borrow().len(), 2);
}

#[tokio::test]
async fn a_limited_use_token_is_asked_for_each_time_and_never_kept() {
    let Bench { app, client, .. } = bench("app-check-limited");
    let (provider, asked) = counted();
    client.activate(&provider, None).await.unwrap();
    assert_eq!(client.get_token(false).await.unwrap().token, "token-1");
    let limited = client.get_limited_use_token().await.unwrap();
    assert_eq!(limited.token, "token-2");
    assert_eq!(token_header(&app, true).await.as_deref(), Some("token-3"));
    assert_eq!(client.get_token(false).await.unwrap().token, "token-1");
    assert_eq!(*asked.borrow(), [false, true, true]);
}

#[tokio::test]
async fn a_request_carries_the_token_once_app_check_is_active() {
    let Bench { app, client, .. } = bench("app-check-header");
    assert_eq!(token_header(&app, false).await, None);
    client.activate(&counted().0, None).await.unwrap();
    assert_eq!(token_header(&app, false).await.as_deref(), Some("token-1"));
}

#[tokio::test]
async fn device_attestation_without_a_native_module_is_unavailable() {
    let Bench { app, client, .. } = bench("app-check-desktop");
    let site_key = "site-key".to_owned();
    for provider in [
        AppCheckProvider::Native(Attestation::AppAttest),
        AppCheckProvider::Native(Attestation::DeviceCheck),
        AppCheckProvider::Native(Attestation::AppAttestWithDeviceCheckFallback),
        AppCheckProvider::Native(Attestation::PlayIntegrity),
        AppCheckProvider::ReCaptchaV3 {
            site_key: site_key.clone(),
        },
        AppCheckProvider::ReCaptchaEnterprise { site_key },
        AppCheckProvider::Platform(PlatformProvider::default()),
    ] {
        let failed = client.activate(&provider, None).await.unwrap_err();
        assert_eq!(failed.code, "core/unavailable", "{provider:?}");
        let failed = client.get_token(false).await.unwrap_err();
        assert_eq!(failed.code, "core/unavailable", "{provider:?}");
        let failed = client.get_limited_use_token().await.unwrap_err();
        assert_eq!(failed.code, "core/unavailable", "{provider:?}");
        assert_eq!(token_header(&app, false).await, None);
    }
}

#[tokio::test]
async fn a_debug_provider_exchanges_its_token_and_a_limited_use_one_says_so() {
    let bench = bench("app-check-debug");
    let provider = AppCheckProvider::Debug {
        token: "demo-nsh-fake-debug-token".to_owned(),
    };
    bench.client.activate(&provider, None).await.unwrap();
    bench
        .exchange
        .answer(200, r#"{"token":"debugged","ttl":"3600s"}"#);
    assert_eq!(
        bench.client.get_token(false).await.unwrap().token,
        "debugged"
    );
    assert_eq!(
        body_of(&bench),
        json!({ "debug_token": "demo-nsh-fake-debug-token" })
    );
    bench.client.get_limited_use_token().await.unwrap();
    assert_eq!(
        body_of(&bench),
        json!({ "debug_token": "demo-nsh-fake-debug-token", "limited_use": true })
    );
    let empty = AppCheckProvider::Debug {
        token: String::new(),
    };
    bench.client.activate(&empty, None).await.unwrap();
    let failed = bench.client.get_token_with(FORCED).await.unwrap_err();
    assert_eq!(failed.code, nsh_firebase_app_check::INVALID_ARGUMENT);
}

#[tokio::test]
async fn the_cache_belongs_to_a_project_and_an_app_id() {
    let store: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
    let mine = bench_with("app-check-mine", Arc::clone(&store));
    mine.client.activate(&counted().0, None).await.unwrap();
    assert_eq!(mine.client.get_token(false).await.unwrap().token, "token-1");

    let mut options = nsh_firebase_core::FirebaseOptions::demo();
    options.project_id = "demo-nsh-other".to_owned();
    let other = initialize_app(options, "app-check-other").unwrap();
    let theirs = AppCheck::with_parts(
        &other,
        Arc::new(RecordingExchange::new()),
        Arc::new(ManualClock::new(1_000)),
        Arc::clone(&store),
        AppCheckOptions::debug(""),
    );
    let (provider, asked) = counted();
    theirs.activate(&provider, None).await.unwrap();
    theirs.get_token(false).await.unwrap();
    assert_eq!(asked.borrow().len(), 1);

    let same = bench_with("app-check-same", store);
    let (provider, asked) = counted();
    same.client.activate(&provider, None).await.unwrap();
    assert_eq!(same.client.get_token(false).await.unwrap().token, "token-1");
    assert!(asked.borrow().is_empty());
}

#[tokio::test]
async fn a_cached_token_is_asked_for_again_once_it_expires() {
    let bench = bench("app-check-expiry");
    let (provider, asked) = counted();
    bench.client.activate(&provider, None).await.unwrap();
    bench.client.get_token(false).await.unwrap();
    bench.clock.advance(58_999);
    bench.client.get_token(false).await.unwrap();
    assert_eq!(asked.borrow().len(), 1);
    bench.clock.advance(1);
    bench.client.get_token(false).await.unwrap();
    assert_eq!(asked.borrow().len(), 2);
}

#[tokio::test]
async fn listeners_hear_each_new_token_once_and_each_failure() {
    let Bench { client, .. } = bench("app-check-listen");
    client.activate(&counted().0, None).await.unwrap();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&heard);
    let listening = client.on_token_changed(move |news| {
        sink.borrow_mut()
            .push(news.map_or_else(|error| error.code.clone(), |token| token.token.clone()));
    });
    client.get_token(false).await.unwrap();
    client.get_token(false).await.unwrap();
    client.get_token_with(FORCED).await.unwrap();
    let failing = CustomProvider::new(|_| async {
        Err(FirebaseError::new("functions/internal", "a secret"))
    });
    let failing = AppCheckProvider::Custom(failing);
    client.activate(&failing, None).await.unwrap();
    let failed = client.get_token_with(FORCED).await.unwrap_err();
    assert_eq!(failed.code, "app-check/token-error");
    assert_eq!(failed.native_code.as_deref(), Some("functions/internal"));
    assert!(!failed.to_string().contains("a secret"));
    drop(listening);
    client.activate(&counted().0, None).await.unwrap();
    client.get_token_with(FORCED).await.unwrap();
    assert_eq!(
        *heard.borrow(),
        ["token-1", "token-2", "app-check/token-error"]
    );
}

#[tokio::test]
async fn a_second_activation_replaces_the_first() {
    let first = bench("app-check-replaced");
    first.client.activate(&counted().0, None).await.unwrap();
    let second = bench("app-check-replaced");
    let (provider, asked) = counted();
    second.client.activate(&provider, None).await.unwrap();
    assert!(token_header(&second.app, false).await.is_some());
    assert_eq!(asked.borrow().len(), 1);
    let failed = first.client.get_limited_use_token().await.unwrap_err();
    assert_eq!(failed.code, "app-check/provider-not-ready");
}

#[tokio::test]
async fn a_wrong_setup_is_refused_with_a_code() {
    let Bench { client, .. } = bench("app-check-setup");
    let failed = client.get_limited_use_token().await.unwrap_err();
    assert_eq!(failed.code, "app-check/provider-not-ready");
    let no_key = AppCheckProvider::ReCaptchaV3 {
        site_key: String::new(),
    };
    let failed = client.activate(&no_key, None).await.unwrap_err();
    assert_eq!(failed.code, nsh_firebase_app_check::INVALID_ARGUMENT);
    let no_token = CustomProvider::new(|_| async {
        Ok(CustomToken {
            token: String::new(),
            expire_time_millis: 1,
        })
    });
    let no_token = AppCheckProvider::Custom(no_token);
    client.activate(&no_token, None).await.unwrap();
    let failed = client.get_token(false).await.unwrap_err();
    assert_eq!(failed.code, nsh_firebase_app_check::INVALID_RESPONSE);
}

#[tokio::test]
async fn a_deleted_app_gives_no_token() {
    let Bench { app, client, .. } = bench("app-check-deleted");
    client.activate(&counted().0, None).await.unwrap();
    client.get_token(false).await.unwrap();
    delete_app(&app);
    assert_eq!(
        client.get_token(false).await.unwrap_err().code,
        "core/app-deleted"
    );
    let failed = client.activate(&counted().0, None).await.unwrap_err();
    assert_eq!(failed.code, "core/app-deleted");
}
