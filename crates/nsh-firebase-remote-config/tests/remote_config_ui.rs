use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use nsh_core::JsonValue;
use nsh_core::element::IntoElement;
use nsh_core::platform::{HttpBody, HttpRequest};
use nsh_core::prelude::*;
use nsh_core::storage::Storage;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::host::{FirebaseHost, HostCallFuture, HostListener};
use nsh_firebase_core::stream::{ConnectionDriver, Opened, ScriptedTransport, StreamEvent};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, FirebaseOptions, SDK_VERSION, Subscription, delete_app,
    initialize_app,
};
use nsh_firebase_installations::{KeyValueStore, MemoryStore};
use nsh_firebase_remote_config::{
    ConfigUpdateObserver, FetchResponse, NativeRemoteConfig, RemoteConfig, RemoteConfigClient,
    RemoteConfigOptions, RemoteConfigSettings, get_remote_config, get_remote_config_with,
};
use nsh_testing::{Headless, StubNetwork, StubResponse, StubRoute};
use serde_json::json;

const T0_MS: u64 = 1_767_258_000_000;
const FID: &str = "c0123456789abcdef-_xyz";
const TOKEN_ROUTE: &str = "POST https://firebaseinstallations.googleapis.com/v1/projects/demo-nsh/installations/*/authTokens:generate";
const FETCH_URL: &str = "https://firebaseremoteconfig.googleapis.com/v1/projects/demo-nsh/namespaces/firebase:fetch?key=demo-nsh-fake-api-key";
const STREAM_URL: &str = "https://firebaseremoteconfigrealtime.googleapis.com/v1/projects/demo-nsh/namespaces/firebase:streamFetchInvalidations?key=demo-nsh-fake-api-key";

fn reply(status: u16, body: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    response
}

fn config(greeting: &str, version: u64) -> StubResponse {
    let body = json!({
        "state": "UPDATE",
        "entries": { "greeting": greeting },
        "templateVersion": version.to_string(),
    });
    let mut response = reply(200, &body.to_string());
    response.headers = vec![("ETag".to_owned(), format!("etag-{version}"))];
    response
}

fn throttled(seconds: u64) -> StubResponse {
    let mut response = reply(429, "");
    response.headers = vec![("Retry-After".to_owned(), seconds.to_string())];
    response
}

fn in_turn(replies: Vec<StubResponse>) -> StubRoute {
    let replies = Mutex::new(VecDeque::from(replies));
    StubRoute::Handler(Arc::new(move |_request, reply_channel| {
        let mut replies = replies.lock().unwrap();
        let next = match replies.len() {
            1 => replies[0].clone(),
            _ => replies.pop_front().unwrap(),
        };
        reply_channel.send(next);
    }))
}

fn started(root: Root, fetch: StubRoute) -> (Headless, Arc<StubNetwork>) {
    let clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_millis(T0_MS));
    let token = reply(200, r#"{"token":"fis-token","expiresIn":"604800s"}"#);
    let network = StubNetwork::new([
        (TOKEN_ROUTE.to_owned(), StubRoute::Response(token)),
        (format!("POST {FETCH_URL}"), fetch),
    ]);
    let network = Arc::new(network.with_clock(clock.clone()));
    let root = root.app_info_json(r#"{"id":"dev.nsh.test","version":"1.2.3","build":7}"#);
    let mut config = EngineConfig::new(root);
    config.clock = clock;
    config.network = Some(Arc::clone(&network) as _);
    (Headless::start(config).unwrap(), network)
}

fn fetches(network: &StubNetwork) -> Vec<HttpRequest> {
    let mut requests = network.requests();
    requests.retain(|request| request.url == FETCH_URL);
    requests
}

fn header(headers: &[(String, String)], name: &str) -> String {
    headers
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn body_of(request: &HttpRequest) -> JsonValue {
    match &request.body {
        HttpBody::Bytes(bytes) => serde_json::from_slice(bytes).unwrap(),
        _ => JsonValue::Null,
    }
}

fn registered(name: &str) -> Arc<FirebaseApp> {
    let record = json!({ "v": 1, "fid": FID, "refreshToken": "refresh" });
    let key = format!("nsh.firebase.installations.{name}");
    Storage::set_item(key, record.to_string()).unwrap();
    initialize_app(FirebaseOptions::demo(), name).unwrap()
}

fn pure(app: &Arc<FirebaseApp>, store: Arc<MemoryStore>) -> Arc<RemoteConfig> {
    let options = RemoteConfigOptions::default();
    Arc::new(RemoteConfig::for_app_with(app, &options, store))
}

fn fresh(name: &str) -> Arc<RemoteConfig> {
    pure(&registered(name), Arc::new(MemoryStore::new()))
}

fn code<T>(result: Result<T, FirebaseError>) -> String {
    result.map_or_else(|error| error.code, |_| "ok".to_owned())
}

macro_rules! scenario {
    ($test:ident, $component:ident, $fetch:expr, $expected:expr, $sent:expr, $run:expr) => {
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
            let (mut app, network) = started(Root::of::<$component>(), in_turn($fetch));
            app.first_render().unwrap();
            app.wait_for_within(&format!("text:{}", $expected), Duration::from_secs(30))
                .unwrap();
            let check: fn(&[HttpRequest]) = $sent;
            check(&fetches(&network));
        }
    };
}

fn sent_once(sent: &[HttpRequest]) {
    assert_eq!(sent.len(), 1);
}

fn sent_twice(sent: &[HttpRequest]) {
    assert_eq!(sent.len(), 2);
}

scenario!(
    a_fetch_sends_the_installation_and_the_reply_activates,
    Fetched,
    vec![config("hello", 1)],
    format!("hello/default true hello/remote 3/default false success {T0_MS}"),
    |sent| {
        sent_once(sent);
        assert_eq!(header(&sent[0].headers, "If-None-Match"), "*");
        assert_eq!(
            body_of(&sent[0]),
            json!({
                "sdk_version": SDK_VERSION,
                "app_instance_id": FID,
                "app_instance_id_token": "fis-token",
                "app_id": "1:000000000000:web:demo-nsh",
                "language_code": "en-US",
                "country_code": "US",
                "time_zone": "UTC",
                "app_version": "1.2.3",
                "app_build": "7",
                "package_name": "dev.nsh.test",
            })
        );
    },
    async {
        let config = fresh("rc-fetched");
        let shown = |key: &str| {
            let value = config.get_value(key);
            format!("{}/{}", value.as_string(), value.source().as_str())
        };
        config
            .set_defaults(&json!({ "greeting": "hello", "count": 3 }))
            .unwrap();
        config.fetch(None).await.unwrap();
        let before = shown("greeting");
        let activated = config.activate();
        let (greeting, count) = (shown("greeting"), shown("count"));
        let info = config.info();
        format!(
            "{before} {activated} {greeting} {count} {} {} {}",
            config.activate(),
            info.last_fetch_status,
            info.fetch_time_ms.unwrap(),
        )
    }
);

scenario!(
    a_second_fetch_within_the_minimum_interval_sends_nothing,
    Cached,
    vec![config("hello", 1)],
    "ok ok ok",
    sent_twice,
    async {
        let config = fresh("rc-cached");
        let first = code(config.fetch(None).await);
        let second = code(config.fetch(None).await);
        let forced = code(config.fetch(Some(Duration::ZERO)).await);
        format!("{first} {second} {forced}")
    }
);

scenario!(
    a_304_keeps_the_config,
    NotModified,
    vec![config("hello", 1), reply(304, "")],
    "true ok false hello",
    |sent| {
        sent_twice(sent);
        assert_eq!(header(&sent[1].headers, "If-None-Match"), "etag-1");
    },
    async {
        let config = fresh("rc-304");
        let activated = config.fetch_and_activate().await.unwrap().activated;
        let again = code(config.fetch(Some(Duration::ZERO)).await);
        let changed = config.activate();
        format!(
            "{activated} {again} {changed} {}",
            config.get_string("greeting")
        )
    }
);

scenario!(
    a_429_holds_later_fetches_back_until_the_services_time_passes,
    HeldBack,
    vec![throttled(3), config("hello", 1)],
    "remote-config/throttled remote-config/throttled throttled ok",
    sent_twice,
    async {
        let config = fresh("rc-429");
        let first = code(config.fetch(None).await);
        let second = code(config.fetch(Some(Duration::ZERO)).await);
        let status = config.last_fetch_status();
        timer(Duration::from_millis(3_100)).await;
        let third = code(config.fetch(None).await);
        format!("{first} {second} {status} {third}")
    }
);

scenario!(
    a_backoff_outlives_the_client,
    ThrottledLater,
    vec![throttled(60)],
    "remote-config/throttled remote-config/throttled",
    sent_once,
    async {
        let app = registered("rc-429-later");
        let store = Arc::new(MemoryStore::new());
        let first = code(pure(&app, Arc::clone(&store)).fetch(None).await);
        let second = code(pure(&app, store).fetch(None).await);
        format!("{first} {second}")
    }
);

scenario!(
    the_services_failures_keep_their_own_codes,
    Failed,
    vec![
        reply(403, ""),
        reply(400, ""),
        reply(200, "<html>"),
        reply(503, "")
    ],
    "remote-config/forbidden remote-config/fetch-failed remote-config/fetch-failed remote-config/fetch-failed failure",
    |sent| assert_eq!(sent.len(), 4),
    async {
        let config = fresh("rc-failed");
        let mut codes = Vec::new();
        for _ in 0..4 {
            codes.push(code(config.fetch(None).await));
        }
        codes.push(config.last_fetch_status());
        codes.join(" ")
    }
);

scenario!(
    a_fetch_the_service_does_not_answer_ends_at_its_timeout,
    TimedOut,
    vec![{
        let mut late = config("hello", 1);
        late.delay = Duration::from_secs(600);
        late
    }],
    "remote-config/fetch-timeout",
    sent_once,
    async {
        let config = fresh("rc-timeout");
        config.set_config_settings(RemoteConfigSettings {
            fetch_timeout: Duration::from_secs(1),
            ..RemoteConfigSettings::default()
        });
        code(config.fetch(None).await)
    }
);

scenario!(
    the_fetched_and_active_config_outlive_the_client,
    Persisted,
    vec![config("hello", 1)],
    "hello ok 1",
    sent_once,
    async {
        let app = registered("rc-persisted");
        let store = Arc::new(MemoryStore::new());
        let first = pure(&app, Arc::clone(&store));
        first.fetch_and_activate().await.unwrap();
        let second = pure(&app, Arc::clone(&store));
        let greeting = second.get_string("greeting");
        let fetched = code(second.fetch(None).await);
        let key = "nsh.firebase.remote-config.rc-persisted.firebase";
        let record: JsonValue = serde_json::from_str(&store.get(key).unwrap()).unwrap();
        format!(
            "{greeting} {fetched} {}",
            record["fetched"]["templateVersion"]
        )
    }
);

scenario!(
    custom_signals_travel_with_the_next_fetch,
    Signals,
    vec![config("hello", 1)],
    "core/invalid-argument core/invalid-argument core/invalid-argument core/invalid-argument ok",
    |sent| {
        let signals = &body_of(&sent[0])["custom_signals"];
        assert_eq!(*signals, json!({ "tier": "gold", "level": "2" }));
    },
    async {
        let config = fresh("rc-signals");
        let set = |key: String, value: JsonValue| {
            code(config.set_custom_signals(&BTreeMap::from([(key, value)])))
        };
        let many = (0..101)
            .map(|index| (format!("k{index}"), json!("v")))
            .collect();
        let refused = [
            set("k".to_owned(), json!(true)),
            set("k".repeat(251), json!("v")),
            set("k".to_owned(), json!("v".repeat(501))),
            code(config.set_custom_signals(&many)),
        ];
        set("dropped".to_owned(), json!("soon"));
        set("dropped".to_owned(), JsonValue::Null);
        set("tier".to_owned(), json!("gold"));
        set("level".to_owned(), json!(2.0));
        let fetched = code(config.fetch(None).await);
        format!("{} {fetched}", refused.join(" "))
    }
);

scenario!(
    a_reset_forgets_everything,
    Reset,
    vec![config("hello", 1)],
    "|no_fetch_yet true",
    |sent| {
        sent_twice(sent);
        assert_eq!(header(&sent[1].headers, "If-None-Match"), "*");
    },
    async {
        let config = fresh("rc-reset");
        config.fetch_and_activate().await.unwrap();
        config.reset();
        let (greeting, status) = (config.get_string("greeting"), config.last_fetch_status());
        let again = config.fetch_and_activate().await.unwrap().activated;
        format!("{greeting}|{status} {again}")
    }
);

scenario!(
    an_initial_fetch_response_is_active_at_once,
    Initial,
    vec![config("hello", 1)],
    "from the server/remote ok core/invalid-argument core/unavailable true",
    |sent| assert!(sent.is_empty()),
    async {
        let app = registered("rc-initial");
        let with = |greeting: &str| RemoteConfigOptions {
            initial_fetch_response: Some(FetchResponse {
                status: 200,
                e_tag: Some("etag-0".to_owned()),
                config: Some(BTreeMap::from([(
                    "greeting".to_owned(),
                    greeting.to_owned(),
                )])),
                ..FetchResponse::default()
            }),
            ..RemoteConfigOptions::default()
        };
        let client = get_remote_config_with(&app, &with("from the server")).unwrap();
        let value = client.get_value("greeting");
        let fetched = code(client.fetch().await);
        let refused = code(get_remote_config_with(&app, &with("another")));
        let resource = code(client.set_defaults_from_resource("defaults").await);
        let tiered = get_remote_config(&app);
        let is_shared = tiered.get_string("greeting") == "from the server"
            && Rc::ptr_eq(&tiered, &get_remote_config(&app));
        let (text, source) = (value.as_string(), value.source().as_str());
        format!("{text}/{source} {fetched} {refused} {resource} {is_shared}")
    }
);

scenario!(
    a_client_with_no_native_side_fetches_over_rest,
    Tiered,
    vec![config("hello", 1)],
    "true hello success ok",
    sent_once,
    async {
        let client = get_remote_config(&registered("rc-tiered"));
        client.ensure_initialized().await.unwrap();
        let activated = client.fetch_and_activate().await.unwrap().activated;
        let info = client.info().await.unwrap();
        let reset = code(client.set_custom_signals(&BTreeMap::new()).await);
        let greeting = client.get_string("greeting");
        format!("{activated} {greeting} {} {reset}", info.last_fetch_status)
    }
);

struct Listening {
    app: Arc<FirebaseApp>,
    client: RemoteConfigClient,
    streams: Arc<ScriptedTransport>,
    heard: Rc<RefCell<Vec<String>>>,
    subscription: Option<Subscription>,
}

fn listening(name: &str) -> Listening {
    let app = registered(name);
    let streams = Arc::new(ScriptedTransport::new());
    let config = pure(&app, Arc::new(MemoryStore::new()));
    let client = RemoteConfigClient::with_parts(&app, config, None, Arc::clone(&streams) as _);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let subscription = Some(client.on_config_update(observer(&heard)));
    Listening {
        app,
        client,
        streams,
        heard,
        subscription,
    }
}

fn observer(heard: &Rc<RefCell<Vec<String>>>) -> ConfigUpdateObserver {
    let (updates, errors) = (Rc::clone(heard), Rc::clone(heard));
    ConfigUpdateObserver::new(
        move |update| {
            let keys: Vec<&str> = update.updated_keys().iter().map(String::as_str).collect();
            updates.borrow_mut().push(format!("[{}]", keys.join(",")));
        },
        move |error| errors.borrow_mut().push(error.code.clone()),
    )
}

impl Listening {
    async fn opened(&self, status: u16) -> Opened {
        let opened = self.next().await;
        opened.driver.emit(StreamEvent::Opened { status });
        opened
    }

    async fn next(&self) -> Opened {
        loop {
            match self.streams.take() {
                Some(opened) => return opened,
                None => timer(Duration::from_millis(50)).await,
            }
        }
    }

    async fn heard(&self) -> String {
        while self.heard.borrow().is_empty() {
            timer(Duration::from_millis(50)).await;
        }
        self.heard.borrow().join(" ")
    }

    async fn opens_within(&self, seconds: u64) -> bool {
        timer(Duration::from_secs(seconds)).await;
        self.streams.take().is_some()
    }
}

fn say(driver: &ConnectionDriver, text: &str) {
    driver.emit(StreamEvent::Chunk(text.as_bytes().to_vec()));
}

scenario!(
    an_invalidation_fetches_the_new_template_and_names_the_changed_keys,
    Invalidated,
    vec![config("hello", 1), config("bye", 2)],
    "[greeting] hello true bye",
    sent_twice,
    async {
        let mut listening = listening("rc-invalidated");
        listening.subscription = None;
        let client = &listening.client;
        client.fetch_and_activate().await.unwrap();
        let _subscription = client.on_config_update(observer(&listening.heard));
        let opened = listening.opened(200).await;
        assert_eq!(opened.request.url, STREAM_URL);
        let headers = &opened.request.headers;
        assert_eq!(
            header(headers, "X-Goog-Firebase-Installations-Auth"),
            "fis-token"
        );
        assert_eq!(header(headers, "If-None-Match"), "etag-1");
        let body: JsonValue = serde_json::from_slice(&opened.request.body).unwrap();
        assert_eq!(
            body,
            json!({
                "project": "demo-nsh",
                "namespace": "firebase",
                "lastKnownVersionNumber": 1,
                "appId": "1:000000000000:web:demo-nsh",
                "sdkVersion": SDK_VERSION,
                "appInstanceId": FID,
            })
        );
        say(&opened.driver, r#"[{"latestTemplate"#);
        say(&opened.driver, r#"VersionNumber":"2"}"#);
        let heard = listening.heard().await;
        let before = client.get_string("greeting");
        let activated = client.activate().await.unwrap();
        format!(
            "{heard} {before} {activated} {}",
            client.get_string("greeting")
        )
    }
);

scenario!(
    a_template_that_never_arrives_is_an_error_after_three_tries,
    NeverArrives,
    vec![config("hello", 1)],
    "remote-config/not-fetched",
    |sent| assert_eq!(sent.len(), 3),
    async {
        let listening = listening("rc-never-arrives");
        let opened = listening.opened(200).await;
        say(&opened.driver, r#"{"latestTemplateVersionNumber":2}"#);
        listening.heard().await
    }
);

scenario!(
    a_disabled_service_and_a_refused_stream_end_the_updates,
    Ended,
    vec![config("hello", 1)],
    "remote-config/unavailable false remote-config/stream-error false",
    |sent| assert!(sent.is_empty()),
    async {
        let disabled = listening("rc-disabled");
        let opened = disabled.opened(200).await;
        say(&opened.driver, r#"{"featureDisabled":true}"#);
        let first = disabled.heard().await;
        let reopened = disabled.opens_within(3).await;
        let refused = listening("rc-refused");
        let _refused = refused.opened(403).await;
        let second = refused.heard().await;
        let retried = refused.opens_within(3).await;
        format!("{first} {reopened} {second} {retried}")
    }
);

scenario!(
    a_bad_message_is_reported_and_a_closed_stream_is_opened_again,
    Reopened,
    vec![config("hello", 1)],
    "remote-config/message-invalid true",
    |sent| assert!(sent.is_empty()),
    async {
        let listening = listening("rc-reopened");
        let opened = listening.opened(200).await;
        say(&opened.driver, "{nope}");
        let heard = listening.heard().await;
        opened.driver.emit(StreamEvent::Closed {
            code: 1000,
            reason: String::new(),
        });
        format!("{heard} {}", listening.opens_within(2).await)
    }
);

scenario!(
    the_last_listener_to_leave_and_a_deleted_app_stop_the_stream,
    Stopped,
    vec![config("hello", 1)],
    "true true false",
    |sent| assert!(sent.is_empty()),
    async {
        let mut left = listening("rc-left");
        let opened = left.opened(200).await;
        left.subscription = None;
        timer(Duration::from_millis(100)).await;
        let is_dropped = opened.driver.is_dropped();
        let deleted = listening("rc-deleted");
        let opened = deleted.opened(200).await;
        delete_app(&deleted.app);
        timer(Duration::from_millis(100)).await;
        let is_also_dropped = opened.driver.is_dropped();
        format!(
            "{is_dropped} {is_also_dropped} {}",
            left.opens_within(3).await
        )
    }
);

#[component]
fn Refusing() -> impl IntoElement {
    let line = signal(String::new());
    spawn(async move {
        let listening = listening("rc-refusing");
        for turn in 1..=8 {
            let opened = listening.next().await;
            opened.driver.emit(StreamEvent::Opened { status: 503 });
            line.set(format!("try {turn}"));
        }
        line.set(listening.heard().await);
    });
    text(move || line.get())
}

#[test]
fn a_stream_that_cannot_connect_backs_off_and_gives_up_after_eight_tries() {
    let (mut app, _) = started(Root::of::<Refusing>(), in_turn(vec![config("hello", 1)]));
    app.first_render().unwrap();
    for turn in 1..8 {
        app.wait_for(&format!("text:try {turn}")).unwrap();
        app.run_for(Duration::from_secs(20)).unwrap();
        assert!(app.shows(&format!("try {turn}")));
        app.fast_forward(Duration::from_secs(4 * 60 * 60)).unwrap();
    }
    app.wait_for("text:remote-config/stream-error").unwrap();
}

thread_local! {
    static HEARING: RefCell<Vec<(String, HostListener)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct Sdk(Mutex<Vec<String>>);

impl FirebaseHost for Sdk {
    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        self.0.lock().unwrap().push(name.to_owned());
        let reply = match name {
            "firebase.remote-config.getAll" => {
                json!({ "values": { "greeting": { "value": "native", "source": "remote" } } })
            }
            "firebase.remote-config.info" => {
                json!({ "lastFetchStatus": "throttled", "fetchTimeMs": 77 })
            }
            _ => json!({}),
        };
        Box::pin(async move { Ok(reply) })
    }

    fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        HEARING.with_borrow_mut(|all| all.push((event.to_owned(), listener)));
        Subscription::new(|| HEARING.with_borrow_mut(Vec::clear))
    }
}

fn emit(event: &str, payload: &JsonValue) {
    let listeners = HEARING.with_borrow(Clone::clone);
    for (name, listener) in listeners {
        if name == event {
            listener(payload);
        }
    }
}

scenario!(
    a_native_side_answers_reads_and_updates,
    Native,
    vec![config("hello", 1)],
    "native/remote default throttled 77 [greeting] remote-config/stream-error ensureInitialized,info,getAll,setDefaults,getAll,startUpdates,stopUpdates,reset no_fetch_yet",
    |sent| assert!(sent.is_empty()),
    async {
        let app = registered("rc-native");
        let sdk = Arc::new(Sdk::default());
        let host = Arc::clone(&sdk) as Arc<dyn FirebaseHost>;
        let native = NativeRemoteConfig::for_app(host, &app);
        let config = pure(&app, Arc::new(MemoryStore::new()));
        let streams = Arc::new(ScriptedTransport::new());
        let client = RemoteConfigClient::with_parts(&app, config, Some(native), streams);
        client.ensure_initialized().await.unwrap();
        client
            .set_defaults(&json!({ "own": "default" }))
            .await
            .unwrap();
        let value = client.get_value("greeting");
        let own = client.get_string("own");
        let status = client.last_fetch_status();
        let fetched_at = client.fetch_time_ms().unwrap();

        let heard = Rc::new(RefCell::new(Vec::new()));
        let subscription = client.on_config_update(observer(&heard));
        timer(Duration::from_millis(50)).await;
        let updated = "firebase.remote-config.updated";
        emit(
            updated,
            &json!({ "app": "rc-native", "keys": ["greeting"] }),
        );
        emit(updated, &json!({ "app": "other", "keys": ["ignored"] }));
        emit(
            "firebase.remote-config.updateError",
            &json!({ "app": "rc-native", "code": "remote-config/stream-error", "message": "broken" }),
        );
        drop(subscription);
        timer(Duration::from_millis(50)).await;
        client.reset().await.unwrap();
        let calls = sdk.0.lock().unwrap().join(",");
        let calls = calls.replace("firebase.remote-config.", "");
        let heard = heard.borrow().join(" ");
        let (text, source) = (value.as_string(), value.source().as_str());
        let reset = client.last_fetch_status();
        format!("{text}/{source} {own} {status} {fetched_at} {heard} {calls} {reset}")
    }
);
