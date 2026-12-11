#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::RefCell,
    fs,
    path::Path,
    rc::Rc,
    sync::{Arc, Mutex},
};

use nsh_firebase_app_check::{
    AppCheck, AppCheckOptions, AppCheckProvider, Attestation, Clock, Exchange, GetTokenOptions,
    ManualClock, MemoryStore, RecordingExchange,
};
use nsh_firebase_core::{
    Capabilities, EventHub, FirebaseApp, FirebaseError, FirebaseHost, FirebaseOptions,
    HostListener, Subscription, host::HostCallFuture, initialize_app, lock, set_default_host,
};
use serde_json::{Value as JsonValue, json};

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

thread_local! {
    static HUB: EventHub = EventHub::new();
}

#[derive(Default)]
struct Module {
    calls: Mutex<Vec<(String, JsonValue)>>,
    failing: Mutex<bool>,
    products: Vec<String>,
    features: Vec<String>,
}

impl Module {
    fn install(products: &[&str], features: &[&str]) -> Arc<Self> {
        let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let module = Arc::new(Self {
            products: owned(products),
            features: owned(features),
            ..Self::default()
        });
        set_default_host(Some(Arc::clone(&module) as Arc<dyn FirebaseHost>));
        module
    }

    fn fail(&self) {
        *lock(&self.failing) = true;
    }

    fn take(&self) -> Vec<(String, JsonValue)> {
        std::mem::take(&mut lock(&self.calls))
    }
}

impl FirebaseHost for Module {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        if name.starts_with("firebase.core.") {
            return Box::pin(std::future::ready(Ok(json!({ "configured": true }))));
        }
        lock(&self.calls).push((name.to_owned(), args));
        let vector = vector(name);
        let reply = if *lock(&self.failing) {
            let coded = format!("nshfb2:{}", vector["errors"][0]);
            Err(FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", coded))
        } else {
            Ok(vector["replies"][0].clone())
        };
        Box::pin(std::future::ready(reply))
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        HUB.with(|hub| hub.on(event, listener))
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            platform: "ios".to_owned(),
            products: self.products.clone(),
            features: self.features.clone(),
            application_id: Some("dev.nsh.demo".to_owned()),
            ..Capabilities::default()
        })
    }
}

fn vector(name: &str) -> JsonValue {
    let mut path = name.split('.').skip(1);
    let product = path.next().unwrap();
    let file = format!(
        "../../contract/vectors/{product}/{}.json",
        path.next().unwrap()
    );
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn event() -> JsonValue {
    let text = include_str!("../../../contract/vectors/appCheck/event.tokenChanged.json");
    serde_json::from_str(text).unwrap()
}

fn app(name: &str) -> Arc<FirebaseApp> {
    initialize_app(FirebaseOptions::demo(), name).unwrap()
}

fn client(name: &str) -> (AppCheck, Arc<RecordingExchange>, Arc<ManualClock>) {
    let exchange = Arc::new(RecordingExchange::new());
    let clock = Arc::new(ManualClock::new(1_000));
    let client = AppCheck::with_parts(
        &app(name),
        Arc::clone(&exchange) as Arc<dyn Exchange>,
        Arc::clone(&clock) as Arc<dyn Clock>,
        Arc::new(MemoryStore::new()),
        AppCheckOptions::debug(""),
    );
    (client, exchange, clock)
}

fn attest() -> AppCheckProvider {
    AppCheckProvider::Native(Attestation::AppAttest)
}

#[tokio::test]
async fn every_call_emits_its_vector_and_maps_its_error() {
    let _turn = TURN.lock().await;
    let module = Module::install(&["appCheck"], &[]);
    let (active, ..) = client("[DEFAULT]");
    active.activate(&attest(), Some(false)).await.unwrap();
    let (fresh, ..) = client("secondary");
    module.take();

    let debug = AppCheckProvider::Debug {
        token: String::new(),
    };
    let get_token = "firebase.appCheck.getToken";
    let auto_refresh = "firebase.appCheck.setAutoRefresh";

    let token = active.get_token(false).await.unwrap();
    assert_eq!(token.token, vector(get_token)["replies"][0]["token"]);
    assert_eq!(
        token.expires_at_ms,
        vector(get_token)["replies"][0]["expiresAtMs"].as_u64()
    );
    fresh.set_token_auto_refresh_enabled(true).await.unwrap();
    active.set_token_auto_refresh_enabled(true).await.unwrap();
    active.activate(&debug, Some(true)).await.unwrap();
    assert_eq!(
        module.take(),
        [
            (get_token.to_owned(), vector(get_token)["args"][1].clone()),
            (
                auto_refresh.to_owned(),
                vector(auto_refresh)["args"][0].clone()
            ),
            (
                auto_refresh.to_owned(),
                vector(auto_refresh)["args"][1].clone()
            ),
            (
                "firebase.appCheck.activate".to_owned(),
                vector("firebase.appCheck.activate")["args"][1].clone()
            ),
        ]
    );

    module.fail();
    let failures = [
        active.get_token(false).await.unwrap_err(),
        fresh
            .set_token_auto_refresh_enabled(true)
            .await
            .unwrap_err(),
        active.activate(&debug, Some(true)).await.unwrap_err(),
    ];
    for failure in failures {
        assert_eq!(failure.code, "app-check/token-error");
    }
    set_default_host(None);
}

#[tokio::test]
async fn a_changed_token_reaches_the_listeners_of_its_app() {
    let _turn = TURN.lock().await;
    let _module = Module::install(&["appCheck"], &[]);
    let (secondary, ..) = client("secondary");
    let (other, ..) = client("[DEFAULT]");
    let heard = Rc::new(RefCell::new(Vec::new()));
    let listen = |client: &AppCheck| {
        let sink = Rc::clone(&heard);
        client.on_token_changed(move |news| sink.borrow_mut().push(news.cloned().unwrap()))
    };
    let _listening = (listen(&secondary), listen(&other));
    let payload = event()["payloads"][0].clone();
    for _ in 0..2 {
        HUB.with(|hub| hub.dispatch("firebase.appCheck.tokenChanged", payload.clone()));
    }
    let heard = heard.borrow();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].token, payload["token"]);
    assert_eq!(heard[0].expires_at_ms, payload["expiresAtMs"].as_u64());
    set_default_host(None);
}

#[tokio::test]
async fn each_provider_is_activated_under_its_wire_name() {
    let _turn = TURN.lock().await;
    let module = Module::install(&["appCheck"], &[]);
    let (client, ..) = client("app-check-names");
    let site_key = "site-key".to_owned();
    for (provider, name) in [
        (
            AppCheckProvider::Native(Attestation::AppAttest),
            "appAttest",
        ),
        (
            AppCheckProvider::Native(Attestation::DeviceCheck),
            "deviceCheck",
        ),
        (
            AppCheckProvider::Native(Attestation::AppAttestWithDeviceCheckFallback),
            "appAttestWithDeviceCheckFallback",
        ),
        (
            AppCheckProvider::Native(Attestation::PlayIntegrity),
            "playIntegrity",
        ),
        (
            AppCheckProvider::ReCaptchaV3 {
                site_key: site_key.clone(),
            },
            "recaptcha",
        ),
        (
            AppCheckProvider::ReCaptchaEnterprise { site_key },
            "recaptchaEnterprise",
        ),
    ] {
        client.activate(&provider, Some(false)).await.unwrap();
        let calls = module.take();
        assert_eq!(calls.len(), 1, "{name}");
        assert_eq!(calls[0].1["provider"], name);
        assert_eq!(calls[0].1["app"], "app-check-names");
    }
    set_default_host(None);
}

#[tokio::test]
async fn a_native_module_given_late_attests_the_next_token() {
    let _turn = TURN.lock().await;
    set_default_host(None);
    let (client, ..) = client("app-check-late");
    let early = client.activate(&attest(), None).await.unwrap_err();
    assert_eq!(early.code, "core/unavailable");
    let module = Module::install(&["appCheck"], &[]);
    let forced = GetTokenOptions {
        force_refresh: true,
        ..GetTokenOptions::default()
    };
    client.get_token_with(forced).await.unwrap();
    client.get_limited_use_token().await.unwrap();
    let calls = module.take();
    assert_eq!(calls[0].0, "firebase.appCheck.activate");
    assert_eq!(
        calls[1].1,
        json!({ "app": "app-check-late", "forceRefresh": true })
    );
    assert_eq!(
        calls[2].1,
        json!({ "app": "app-check-late", "limitedUse": true })
    );
    set_default_host(None);
}

#[tokio::test]
async fn recaptcha_runs_in_the_page_and_a_refused_exchange_is_held_back() {
    let _turn = TURN.lock().await;
    let module = Module::install(&[], &["recaptcha"]);
    let (client, exchange, clock) = client("app-check-recaptcha");
    let provider = AppCheckProvider::ReCaptchaV3 {
        site_key: "site-key".to_owned(),
    };
    client.activate(&provider, None).await.unwrap();
    exchange.answer(503, "{}");
    let refused = client.get_token(false).await.unwrap_err();
    assert_eq!(refused.code, "app-check/exchange-failed");
    let held = client.get_token(false).await.unwrap_err();
    assert_eq!(held.code, "app-check/throttled");
    assert_eq!(exchange.requests().len(), 1);
    clock.advance(1_000);
    exchange.answer(200, r#"{"token":"v3","ttl":"3600s"}"#);
    assert_eq!(client.get_token(false).await.unwrap().token, "v3");
    let claim = json!({ "siteKey": "site-key", "action": "fire_app_check", "enterprise": false });
    let recaptcha = ("firebase.auth.recaptcha".to_owned(), claim);
    assert_eq!(module.take(), [recaptcha.clone(), recaptcha]);

    let request = exchange.requests().pop().unwrap();
    assert!(request.url.contains(":exchangeRecaptchaV3Token?"));
    let bundle = (
        "X-Ios-Bundle-Identifier".to_owned(),
        "dev.nsh.demo".to_owned(),
    );
    assert!(request.headers.contains(&bundle));

    module.fail();
    let failed = client.get_limited_use_token().await.unwrap_err();
    assert_eq!(failed.code, "app-check/token-error");
    assert_eq!(
        failed.native_code.as_deref(),
        vector("firebase.auth.recaptcha")["errors"][0]["code"].as_str()
    );
    set_default_host(None);
}
