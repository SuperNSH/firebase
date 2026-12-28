use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use nsh_core::{JsonValue, platform::HttpRequest, prelude::*};
use nsh_engine::{Clock, EngineConfig, Network, Root};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app};
use nsh_firebase_database::{
    Database, EngineReconnect, ListenHandle, StreamSink, StreamTask, StreamTransport,
};
use nsh_testing::{Headless, StubHandler, StubNetwork, StubReply, StubResponse, StubRoute};
use serde_json::json;

fn clock_start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000)
}

fn start_with_network(root: Root, network: Arc<StubNetwork>) -> Headless {
    let mut config = EngineConfig::new(root);
    config.clock = Clock::manual(clock_start());
    config.network = Some(Arc::clone(&network) as Arc<dyn Network>);
    Headless::start(config).unwrap()
}

fn show(value: Option<&JsonValue>) -> String {
    value
        .map(JsonValue::to_string)
        .unwrap_or_else(|| "none".to_owned())
}

fn failed(error: FirebaseError) -> String {
    error.to_string()
}

#[component]
fn CrudApp() -> impl IntoElement {
    let app = initialize_app(FirebaseOptions::demo(), "db-ui").unwrap();
    let db = Database::from_app(&app, never_transport()).unwrap();
    let line = signal(String::new());
    let last_push = signal(String::new());
    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("set")
                .on_press({
                    let r#ref = db.r#ref("ui-todos").child("one");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            match r#ref.set(&json!({"done": false, "title": "one"})).await {
                                Ok(()) => line.set("set: ok".to_owned()),
                                Err(error) => line.set(format!("set: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("set")),
        )
        .child(
            view()
                .test_id("get")
                .on_press({
                    let r#ref = db.r#ref("ui-todos").child("one");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            match r#ref.get().await {
                                Ok(value) => line.set(format!("get: {}", show(value.as_ref()))),
                                Err(error) => line.set(format!("get: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("get")),
        )
        .child(
            view()
                .test_id("update")
                .on_press({
                    let r#ref = db.r#ref("ui-multi");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            let done = async {
                                r#ref.set(&json!({"a": 1, "b": {"c": 1}})).await?;
                                r#ref.update(&json!({"a": 9, "b/d": 7})).await?;
                                r#ref.get().await
                            };
                            match done.await {
                                Ok(value) => line.set(format!("multi: {}", show(value.as_ref()))),
                                Err(error) => line.set(format!("multi: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("update")),
        )
        .child(
            view()
                .test_id("remove")
                .on_press({
                    let r#ref = db.r#ref("ui-todos").child("one");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            let removed = async {
                                r#ref.remove().await?;
                                r#ref.get().await
                            };
                            match removed.await {
                                Ok(value) => line.set(format!("removed: {}", show(value.as_ref()))),
                                Err(error) => line.set(format!("removed: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("remove")),
        )
        .child(
            view()
                .test_id("push")
                .on_press({
                    let r#ref = db.r#ref("ui-pushed");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            let Ok(first) = r#ref.push(&json!({"n": 1})).await else {
                                line.set("push: error".to_owned());
                                return;
                            };
                            match r#ref.push(&json!({"n": 2})).await {
                                Ok(second) => {
                                    last_push.set(second.clone());
                                    line.set(format!(
                                        "push: {} {} {}",
                                        first.len(),
                                        second.len(),
                                        first < second
                                    ));
                                }
                                Err(error) => line.set(format!("push: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("push")),
        )
        .child(
            view()
                .test_id("push-next")
                .on_press({
                    let r#ref = db.r#ref("ui-pushed");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            match r#ref.push(&json!({"n": 3})).await {
                                Ok(id) => {
                                    let previous = last_push.get_untracked();
                                    last_push.set(id.clone());
                                    line.set(format!(
                                        "push-next: {} < {} = {}",
                                        previous,
                                        id,
                                        previous < id
                                    ));
                                }
                                Err(error) => line.set(format!("push-next: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("push next")),
        )
        .child(
            view()
                .test_id("transaction")
                .on_press({
                    let r#ref = db.r#ref("ui-count");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            let result = r#ref
                                .transaction(|current| {
                                    let at = current.and_then(JsonValue::as_i64).unwrap_or(0);
                                    Some(json!(at + 1))
                                })
                                .await;
                            match result {
                                Ok(result) => line.set(format!(
                                    "transaction: committed={} snapshot={}",
                                    result.committed,
                                    show(result.snapshot.as_ref())
                                )),
                                Err(error) => line.set(format!("transaction: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("transaction")),
        )
        .child(
            view()
                .test_id("query")
                .on_press({
                    let r#ref = db.r#ref("ui-scores");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            let read = r#ref.order_by_child("score").limit_to_first(2).get().await;
                            match read {
                                Ok(Some(value)) => {
                                    let keys: Vec<String> = value
                                        .as_object()
                                        .map(|entries| entries.keys().cloned().collect())
                                        .unwrap_or_default();
                                    line.set(format!("query: {}", keys.join(" ")));
                                }
                                Ok(None) => line.set("query: none".to_owned()),
                                Err(error) => line.set(format!("query: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("query")),
        )
        .child(
            view()
                .test_id("get-missing")
                .on_press({
                    let r#ref = db.r#ref("ui-nowhere");
                    move || {
                        let r#ref = r#ref.clone();
                        spawn(async move {
                            match r#ref.get().await {
                                Ok(_) => line.set("get-missing: answered".to_owned()),
                                Err(error) => line.set(format!("get-missing: {}", failed(error))),
                            }
                        });
                    }
                })
                .child(text("get missing")),
        )
        .child(
            view()
                .test_id("listen-bad")
                .on_press({
                    let r#ref = db.r#ref("ui-bad").limit_to_first(2).limit_to_last(2);
                    move || match r#ref.on_value() {
                        Ok(_) => line.set("listen-bad: opened".to_owned()),
                        Err(error) => line.set(format!("listen-bad: {}", failed(error))),
                    }
                })
                .child(text("listen bad")),
        )
}

fn never_transport() -> Arc<dyn StreamTransport> {
    struct Never;
    impl StreamTransport for Never {
        fn open(&self, request: HttpRequest, _sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
            panic!("a stream opened where none should: {}", request.url);
        }
    }
    Arc::new(Never)
}

fn route(method: &str, url: &str, status: u16, body: &str) -> (String, StubRoute) {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    (format!("{method} {url}"), response.into())
}

fn routes_of(pairs: Vec<(&str, &str, u16, &str)>) -> Arc<StubNetwork> {
    Arc::new(StubNetwork::new(pairs.into_iter().map(
        |(method, url, status, body)| route(method, url, status, body),
    )))
}

#[test]
fn set_then_get_round_trips_through_the_stubbed_rest() {
    let network = routes_of(vec![
        (
            "PUT",
            "http://127.0.0.1:19000/ui-todos/one.json",
            200,
            r#"{"done":false,"title":"one"}"#,
        ),
        (
            "GET",
            "http://127.0.0.1:19000/ui-todos/one.json",
            200,
            r#"{"done":false,"title":"one"}"#,
        ),
    ]);
    let mut app = start_with_network(Root::of::<CrudApp>(), network);
    app.wait_for("text:get missing").unwrap();
    app.press("id:set").unwrap();
    app.wait_for("text:set: ok").unwrap();
    app.press("id:get").unwrap();
    app.wait_for(r#"text:get: {"done":false,"title":"one"}"#)
        .unwrap();
}

#[test]
fn update_merges_multi_paths_and_get_shows_the_merge() {
    let network = routes_of(vec![
        ("PUT", "http://127.0.0.1:19000/ui-multi.json", 200, ""),
        ("PATCH", "http://127.0.0.1:19000/ui-multi.json", 200, ""),
        (
            "GET",
            "http://127.0.0.1:19000/ui-multi.json",
            200,
            r#"{"a":9,"b":{"c":1,"d":7}}"#,
        ),
    ]);
    let mut app = start_with_network(Root::of::<CrudApp>(), network);
    app.wait_for("text:get missing").unwrap();
    app.press("id:update").unwrap();
    app.wait_for(r#"text:multi: {"a":9,"b":{"c":1,"d":7}}"#)
        .unwrap();
}

#[test]
fn remove_deletes_and_the_read_back_is_none() {
    let network = routes_of(vec![
        (
            "DELETE",
            "http://127.0.0.1:19000/ui-todos/one.json",
            200,
            "null",
        ),
        (
            "GET",
            "http://127.0.0.1:19000/ui-todos/one.json",
            200,
            "null",
        ),
    ]);
    let mut app = start_with_network(Root::of::<CrudApp>(), network);
    app.wait_for("text:get missing").unwrap();
    app.press("id:remove").unwrap();
    app.wait_for("text:removed: none").unwrap();
}

#[test]
fn push_ids_stay_ordered_within_and_across_milliseconds() {
    let network = routes_of(vec![(
        "PUT",
        "http://127.0.0.1:19000/ui-pushed/*.json",
        200,
        "",
    )]);
    let mut app = start_with_network(Root::of::<CrudApp>(), network);
    app.wait_for("text:get missing").unwrap();
    app.press("id:push").unwrap();
    app.wait_for("text:push: 20 20 true").unwrap();
    app.run_for(Duration::from_millis(1)).unwrap();
    app.press("id:push-next").unwrap();
    app.wait_for("text:/^push-next: [^ ]+ < [^ ]+ = true$/")
        .unwrap();
}

#[test]
fn a_transaction_rebuilds_on_412_and_commits() {
    let get_handler: StubHandler = {
        let calls = Arc::new(AtomicUsize::new(0));
        Arc::new(move |_request, reply: StubReply| {
            let which = calls.fetch_add(1, Ordering::SeqCst) + 1;
            let mut response = StubResponse::default();
            response.status = 200;
            response.headers = vec![("ETag".to_owned(), format!("etag-{which}"))];
            response.body = b"5".to_vec();
            reply.send(response);
        })
    };
    let put_handler: StubHandler = {
        let calls = Arc::new(AtomicUsize::new(0));
        Arc::new(move |_request, reply: StubReply| {
            let which = calls.fetch_add(1, Ordering::SeqCst);
            let mut response = StubResponse::default();
            if which == 0 {
                response.status = 412;
                response.headers = vec![("ETag".to_owned(), "etag-2".to_owned())];
                response.body = b"6".to_vec();
            } else {
                response.status = 200;
                response.body = b"7".to_vec();
            }
            reply.send(response);
        })
    };
    let network = Arc::new(StubNetwork::new(vec![
        (
            "GET http://127.0.0.1:19000/ui-count.json".to_owned(),
            StubRoute::Handler(get_handler),
        ),
        (
            "PUT http://127.0.0.1:19000/ui-count.json".to_owned(),
            StubRoute::Handler(put_handler),
        ),
    ]));
    let mut app = start_with_network(Root::of::<CrudApp>(), Arc::clone(&network));
    app.wait_for("text:get missing").unwrap();
    app.press("id:transaction").unwrap();
    app.wait_for("text:transaction: committed=true snapshot=7")
        .unwrap();
    let requests = network.requests();
    let gets: Vec<_> = requests.iter().filter(|r| r.method == "GET").collect();
    let puts: Vec<_> = requests.iter().filter(|r| r.method == "PUT").collect();
    assert_eq!(gets.len(), 2, "{:?}", network.requests());
    assert_eq!(puts.len(), 2);
    for get in &gets {
        assert!(
            has_header(&get.headers, "x-firebase-etag", "true"),
            "the transaction read carries X-Firebase-ETag: {:?}",
            get.headers
        );
    }
    assert!(has_header(&puts[0].headers, "if-match", "etag-1"));
    assert!(has_header(&puts[1].headers, "if-match", "etag-2"));
}

fn has_header(headers: &[(String, String)], name: &str, value: &str) -> bool {
    headers
        .iter()
        .any(|(header, got)| header.eq_ignore_ascii_case(name) && got == value)
}

#[test]
fn a_queried_get_encodes_the_params_and_sorts_children() {
    let url = "http://127.0.0.1:19000/ui-scores.json?orderBy=%22score%22&limitToFirst=2";
    let network = routes_of(vec![(
        "GET",
        url,
        200,
        r#"{"b":{"score":9},"d":{"score":1},"a":{"score":5}}"#,
    )]);
    let mut app = start_with_network(Root::of::<CrudApp>(), network);
    app.wait_for("text:get missing").unwrap();
    app.press("id:query").unwrap();
    app.wait_for("text:query: d a b").unwrap();
}

#[test]
fn a_request_no_route_lists_is_a_network_failure() {
    let mut app = start_with_network(Root::of::<CrudApp>(), routes_of(vec![]));
    app.wait_for("text:get missing").unwrap();
    app.press("id:get-missing").unwrap();
    app.wait_for("text:/^get-missing: core\\/network/").unwrap();
}

#[test]
fn a_listener_on_an_invalid_query_fails_at_subscribe_time() {
    let mut app = start_with_network(Root::of::<CrudApp>(), routes_of(vec![]));
    app.wait_for("text:get missing").unwrap();
    app.press("id:listen-bad").unwrap();
    app.wait_for("text:/^listen-bad: core\\/invalid-argument/")
        .unwrap();
}

type Script = (Vec<u8>, bool);

struct ScriptedTransport {
    scripts: &'static OnceLock<Vec<Script>>,
    opens: &'static Mutex<Vec<String>>,
    taken: AtomicUsize,
}

impl StreamTransport for ScriptedTransport {
    fn open(&self, request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
        let accept = request
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("accept"))
            .map(|(_, value)| value.as_str())
            .unwrap_or("");
        self.opens
            .lock()
            .unwrap()
            .push(format!("{}\naccept:{}", request.url, accept));
        let index = self.taken.fetch_add(1, Ordering::SeqCst);
        let (chunk, ends) = self
            .scripts
            .get()
            .and_then(|scripts| scripts.get(index).cloned())
            .unwrap_or_else(|| panic!("script {index} missing"));
        sink.head(200);
        if !chunk.is_empty() {
            sink.data(chunk);
        }
        if ends {
            sink.end();
        }
        Box::new(NoTask)
    }
}

struct NoTask;

impl StreamTask for NoTask {
    fn cancel(self: Box<Self>) {}
}

static RECONNECT_SCRIPTS: OnceLock<Vec<Script>> = OnceLock::new();
static RECONNECT_OPEN_URLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static OFF_SCRIPTS: OnceLock<Vec<Script>> = OnceLock::new();
static OFF_OPEN_URLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn frames(parts: &[&str]) -> Vec<u8> {
    parts.concat().into_bytes()
}

fn listener_db(transport: Arc<dyn StreamTransport>) -> Arc<Database> {
    let app = initialize_app(FirebaseOptions::demo(), "db-ui").unwrap();
    Database::from_app(&app, transport).unwrap()
}

#[component]
fn ListenerApp() -> impl IntoElement {
    let db = listener_db(Arc::new(ScriptedTransport {
        scripts: &RECONNECT_SCRIPTS,
        opens: &RECONNECT_OPEN_URLS,
        taken: AtomicUsize::new(0),
    }));
    let signals = db.r#ref("ui-live").on_value().unwrap();
    view()
        .flex_1()
        .gap_1()
        .child(text(move || {
            format!(
                "live: {} {}",
                signals.status.get().label(),
                show(signals.value.get().as_ref())
            )
        }))
        .child(text("listen"))
}

#[test]
fn the_listener_receives_then_reconnects_and_resyncs_from_the_put() {
    let _ = RECONNECT_SCRIPTS.set(vec![
        (
            frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n"]),
            true,
        ),
        (
            frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":2}}\n\n"]),
            false,
        ),
    ]);
    let mut app = start_with_network(Root::of::<ListenerApp>(), routes_of(vec![]));
    app.wait_for(r#"text:live: reconnecting {"a":1}"#).unwrap();
    assert_eq!(RECONNECT_OPEN_URLS.lock().unwrap().len(), 1);
    app.run_for(Duration::from_millis(1_100)).unwrap();
    app.wait_for(r#"text:live: live {"a":2}"#).unwrap();
    assert_eq!(RECONNECT_OPEN_URLS.lock().unwrap().len(), 2);
    assert_eq!(
        RECONNECT_OPEN_URLS.lock().unwrap()[0],
        "http://127.0.0.1:19000/ui-live.json\naccept:text/event-stream"
    );
}

#[component]
fn ListenerOffApp() -> impl IntoElement {
    let db = listener_db(Arc::new(ScriptedTransport {
        scripts: &OFF_SCRIPTS,
        opens: &OFF_OPEN_URLS,
        taken: AtomicUsize::new(0),
    }));
    let signals = db.r#ref("ui-live").on_value().unwrap();
    let handle = signals.handle.clone();
    view()
        .flex_1()
        .gap_1()
        .child(text(move || {
            format!(
                "live: {} {}",
                signals.status.get().label(),
                show(signals.value.get().as_ref())
            )
        }))
        .child(
            view()
                .test_id("off")
                .on_press(move || handle.off())
                .child(text("off")),
        )
}

#[test]
fn off_during_the_backoff_stops_the_reconnecting() {
    let _ = OFF_SCRIPTS.set(vec![(
        frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n"]),
        true,
    )]);
    let mut app = start_with_network(Root::of::<ListenerOffApp>(), routes_of(vec![]));
    app.wait_for(r#"text:live: reconnecting {"a":1}"#).unwrap();
    app.press("id:off").unwrap();
    app.run_for(Duration::from_millis(2_000)).unwrap();
    assert_eq!(OFF_OPEN_URLS.lock().unwrap().len(), 1);
    assert_eq!(
        app.screen().count(r#"text:live: reconnecting {"a":1}"#),
        Ok(1),
        "{:?}",
        app.screen().count("text:")
    );
}

fn on_the_network(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name("network".to_owned())
        .spawn(work)
        .expect("a thread stands in for the network")
        .join()
        .expect("the network thread ends");
}

struct ThreadTransport;

impl StreamTransport for ThreadTransport {
    fn open(&self, _request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
        on_the_network(move || {
            sink.head(200);
            sink.data(frames(&[
                "event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n",
            ]));
        });
        Box::new(NoTask)
    }
}

#[component]
fn ThreadedListenerApp() -> impl IntoElement {
    let db = listener_db(Arc::new(ThreadTransport));
    let signals = db.r#ref("ui-live").on_value().unwrap();
    view().child(text(move || {
        format!(
            "live: {} {}",
            signals.status.get().label(),
            show(signals.value.get().as_ref())
        )
    }))
}

#[test]
fn a_stream_read_on_another_thread_reaches_the_signals_on_the_engine() {
    let mut app = start_with_network(Root::of::<ThreadedListenerApp>(), routes_of(vec![]));
    app.wait_for(r#"text:live: live {"a":1}"#).unwrap();
}

static LEFT_SINKS: Mutex<Vec<Arc<dyn StreamSink>>> = Mutex::new(Vec::new());
static LEFT_HANDLE: Mutex<Option<ListenHandle>> = Mutex::new(None);
static LEFT_SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct KeptSinks;

impl StreamTransport for KeptSinks {
    fn open(&self, _request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
        LEFT_SINKS.lock().unwrap().push(sink);
        Box::new(NoTask)
    }
}

#[component]
fn LeftPageApp() -> impl IntoElement {
    let shown = signal(true);
    view()
        .child(
            view()
                .test_id("leave")
                .on_press(move || shown.set(false))
                .child(text("leave")),
        )
        .child(text(move || {
            if shown.get() {
                "on the page"
            } else {
                "left the page"
            }
            .to_owned()
        }))
        .child(when(
            move || shown.get(),
            || {
                let handle = listener_db(Arc::new(KeptSinks))
                    .r#ref("ui-live")
                    .listen(
                        Arc::new(EngineReconnect),
                        Arc::new(|value, status| {
                            LEFT_SEEN.lock().unwrap().push(format!(
                                "{} {}",
                                status.label(),
                                show(value)
                            ));
                        }),
                    )
                    .unwrap();
                *LEFT_HANDLE.lock().unwrap() = Some(handle);
                text("page")
            },
        ))
}

#[test]
fn a_listener_outlives_the_component_that_started_it() {
    let mut app = start_with_network(Root::of::<LeftPageApp>(), routes_of(vec![]));
    app.wait_for("text:page").unwrap();
    app.press("id:leave").unwrap();
    app.wait_for("text:left the page").unwrap();

    let sink = LEFT_SINKS.lock().unwrap()[0].clone();
    let reader = Arc::clone(&sink);
    on_the_network(move || {
        reader.head(200);
        reader.data(frames(&[
            "event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n",
        ]));
    });
    app.run_for(Duration::from_millis(50)).unwrap();
    assert_eq!(
        LEFT_SEEN.lock().unwrap().last().map(String::as_str),
        Some(r#"live {"a":1}"#)
    );

    on_the_network(move || sink.end());
    app.run_for(Duration::from_millis(50)).unwrap();
    app.run_for(Duration::from_millis(1_500)).unwrap();
    assert_eq!(LEFT_SINKS.lock().unwrap().len(), 2);

    LEFT_HANDLE.lock().unwrap().take().unwrap().off();
}
