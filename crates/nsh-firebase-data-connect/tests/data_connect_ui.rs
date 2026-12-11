use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

use futures_util::FutureExt;
use nsh_core::{
    platform::{HttpBody, HttpRequest},
    prelude::*,
};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{
    FirebaseOptions, Subscription, delete_app, initialize_app,
    stream::{Opened, ScriptedTransport, SocketMessage, StreamEvent},
};
use nsh_firebase_data_connect::{
    CacheSettings, CacheStorage, CallerSdkType, ConnectorConfig, DataConnectError,
    DataConnectSettings, EmulatorSettings, FirebaseDataConnect, QueryFetchPolicy, QueryOptions,
    QueryResult, get_data_connect,
};
use nsh_testing::{Headless, StubNetwork, StubReply, StubResponse, StubRoute, WAIT};
use serde_json::{Value, json};

const SERVICE: &str = "demo-nsh/locations/us-west2/services/nsh";
const U1: &str = "h.eyJzdWIiOiJ1MSJ9.s";
const U1_AGAIN: &str = "h.eyJzdWIiOiJ1MSJ9.t";
const U2: &str = "h.eyJzdWIiOiJ1MiJ9.s";

#[derive(Clone)]
struct Scene {
    line: Signal<String>,
    data_connect: FirebaseDataConnect,
    held: Rc<RefCell<Vec<Subscription>>>,
}

impl Scene {
    fn say(&self, text: impl std::fmt::Display) {
        let shown = self.line.get();
        self.line.set(format!("{shown} {text}"));
    }

    fn say_result(&self, result: Result<QueryResult<Value>, DataConnectError>) {
        match result {
            Ok(result) => self.say(format!("{:?}={}", result.source, result.data)),
            Err(error) => self.say(error.code),
        }
    }

    fn query(&self, name: &'static str, options: QueryOptions) {
        let scene = self.clone();
        spawn(async move {
            let query = scene.data_connect.query(name, &()).unwrap();
            scene.say_result(query.execute_with(options).await);
        });
    }

    fn mutate(&self, name: &'static str) {
        let scene = self.clone();
        spawn(async move {
            scene.say_result(scene.data_connect.execute_mutation(name, &()).await);
        });
    }

    fn subscribe(&self, name: &str, tag: &'static str) {
        let scene = self.clone();
        let query = self.data_connect.query(name, &()).unwrap();
        let subscription = query.subscribe(move |result| {
            scene.say(tag);
            scene.say_result(result);
        });
        self.held.borrow_mut().push(subscription);
    }

    fn sign_in(&self, token: &'static str) {
        let app = self.data_connect.app();
        app.set_auth_token_provider(move |_| {
            async move { Ok(Some(token.to_owned())) }.boxed_local()
        });
        app.notify_auth_token_changed(Some(token));
    }
}

type Scenario = fn(&Scene, &str);

#[derive(Clone)]
struct Script {
    name: &'static str,
    scenario: Scenario,
    transport: Arc<ScriptedTransport>,
}

static TURN: Mutex<()> = Mutex::new(());
static SCRIPT: LazyLock<Mutex<Option<Script>>> = LazyLock::new(Mutex::default);

#[component]
fn Theater() -> impl IntoElement {
    let script = SCRIPT.lock().unwrap().clone().unwrap();
    let app = initialize_app(FirebaseOptions::demo(), script.name).unwrap();
    let settings = DataConnectSettings {
        cache: Some(CacheSettings {
            storage: CacheStorage::Memory,
            max_age: Duration::from_secs(10),
        }),
        sdk_type: CallerSdkType::Generated,
        transport: Some(script.transport),
    };
    let config = ConnectorConfig::new("us-west2", "movies", "nsh");
    let data_connect = get_data_connect(&app, config, settings);
    data_connect.use_data_connect_emulator("127.0.0.1", 19_399, EmulatorSettings::default());
    let line = signal(String::from("ready"));
    let scene = Scene {
        line,
        data_connect,
        held: Rc::default(),
    };
    let button = |step: &'static str| {
        let scene = scene.clone();
        let scenario = script.scenario;
        view()
            .test_id(step)
            .on_press(move || scenario(&scene, step))
            .child(text(step))
    };
    view()
        .child(text(move || line.get()))
        .child(button("one"))
        .child(button("two"))
        .child(button("three"))
        .child(button("four"))
}

struct Show {
    app: Headless,
    network: Arc<StubNetwork>,
    transport: Arc<ScriptedTransport>,
    _turn: MutexGuard<'static, ()>,
}

type Answer = fn(&HttpRequest) -> (u16, Value);

impl Show {
    fn new(name: &'static str, answer: Answer, scenario: Scenario) -> Self {
        let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let transport = Arc::new(ScriptedTransport::new());
        *SCRIPT.lock().unwrap() = Some(Script {
            name,
            scenario,
            transport: transport.clone(),
        });
        let routes = ["executeQuery", "executeMutation"].map(|method| {
            let route =
                StubRoute::Handler(Arc::new(move |request: HttpRequest, reply: StubReply| {
                    let (status, body) = answer(&request);
                    let mut response = StubResponse::default();
                    response.status = status;
                    response.body = body.to_string().into_bytes();
                    reply.send(response);
                }));
            let url = format!(
                "POST http://127.0.0.1:19399/v1/projects/{SERVICE}/connectors/movies:{method}"
            );
            (url, route)
        });
        let clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
        let network = Arc::new(StubNetwork::new(routes.to_vec()).with_clock(clock.clone()));
        let mut config = EngineConfig::new(Root::of::<Theater>());
        config.clock = clock;
        config.network = Some(network.clone());
        let mut app = Headless::start(config).unwrap();
        app.wait_for("text:ready").unwrap();
        Self {
            app,
            network,
            transport,
            _turn: turn,
        }
    }

    fn step(&mut self, step: &str) {
        self.app.press(&format!("id:{step}")).unwrap();
    }

    fn shows(&mut self, text: &str) {
        self.app
            .wait_until(&format!("`{text}`"), WAIT, |screen| {
                screen.texts().iter().any(|shown| shown.ends_with(text))
            })
            .unwrap();
    }

    fn eventually<T>(what: &str, mut find: impl FnMut() -> Option<T>) -> T {
        for _ in 0..1000 {
            if let Some(found) = find() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never happened: {what}");
    }

    fn socket(&mut self) -> Socket {
        let opened = Self::eventually("a socket", || self.transport.take());
        assert!(opened.is_socket);
        opened.driver.emit(StreamEvent::Opened { status: 101 });
        Socket(opened)
    }
}

struct Socket(Opened);

impl Socket {
    fn frame(&mut self) -> Value {
        Show::eventually("a frame", || {
            match self.0.driver.next_message().now_or_never()?? {
                SocketMessage::Text(text) => serde_json::from_str(&text).ok(),
                SocketMessage::Binary(_) => None,
            }
        })
    }

    fn reply(&self, body: Value) {
        self.0.driver.emit(StreamEvent::Text(body.to_string()));
    }

    fn answer(&self, frame: &Value, data: Value) {
        self.reply(json!({ "result": { "requestId": frame["requestId"], "data": data } }));
    }

    fn drop_connection(&self) {
        self.0.driver.fail("core/network", "gone");
    }

    fn wait_closed(&self) {
        Show::eventually("the socket closes", || {
            self.0.driver.is_dropped().then_some(())
        });
    }
}

fn header(request: &HttpRequest, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn body(request: &HttpRequest) -> Value {
    match &request.body {
        HttpBody::Bytes(bytes) => serde_json::from_slice(bytes).unwrap(),
        _ => Value::Null,
    }
}

fn no_answer(_: &HttpRequest) -> (u16, Value) {
    (500, Value::Null)
}

fn server_only() -> QueryOptions {
    QueryOptions {
        fetch_policy: QueryFetchPolicy::ServerOnly,
        ..QueryOptions::default()
    }
}

fn cache_only() -> QueryOptions {
    QueryOptions {
        fetch_policy: QueryFetchPolicy::CacheOnly,
        ..QueryOptions::default()
    }
}

#[test]
fn an_operation_is_a_post_to_its_connector() {
    let mut show = Show::new(
        "dc-rest",
        |_| (200, json!({ "data": { "n": 1 } })),
        |scene, _| {
            scene.sign_in(U1);
            let app = scene.data_connect.app();
            app.set_app_check_token_provider(|_| {
                async { Ok(Some("check-token".to_owned())) }.boxed_local()
            });
            let scene = scene.clone();
            spawn(async move {
                let variables = json!({ "input": "x" });
                let query = scene.data_connect.execute_query("List", &variables).await;
                scene.say_result(query);
                let mutation = scene.data_connect.execute_mutation("Add", &()).await;
                scene.say_result(mutation);
            });
        },
    );
    show.step("one");
    show.shows(r#"ready Server={"n":1} Server={"n":1}"#);
    let requests = show.network.requests();
    let name = format!("projects/{SERVICE}/connectors/movies");
    assert_eq!(
        requests.iter().map(body).collect::<Vec<_>>(),
        [
            json!({ "name": name, "operationName": "List", "variables": { "input": "x" } }),
            json!({ "name": name, "operationName": "Add" }),
        ]
    );
    let request = &requests[0];
    assert_eq!(
        header(request, "X-Firebase-Auth-Token").as_deref(),
        Some(U1)
    );
    assert_eq!(
        header(request, "X-Firebase-AppCheck").as_deref(),
        Some("check-token")
    );
    assert_eq!(
        header(request, "X-Firebase-GMPID"),
        Some(FirebaseOptions::demo().app_id)
    );
    assert!(
        header(request, "X-Goog-Api-Client")
            .unwrap()
            .ends_with(" nsh/gen")
    );
}

#[test]
fn an_operation_is_tried_again_once_with_a_fresh_token() {
    let mut show = Show::new(
        "dc-unauthorized",
        |request| match header(request, "X-Firebase-Auth-Token").as_deref() {
            Some(U1_AGAIN) if body(request)["operationName"] == "Fresh" => {
                (200, json!({ "data": 1 }))
            }
            _ => (401, Value::Null),
        },
        |scene, step| {
            let fresh = Rc::new(std::cell::Cell::new(U1));
            scene
                .data_connect
                .app()
                .set_auth_token_provider(move |forced| {
                    if forced {
                        fresh.set(U1_AGAIN);
                    }
                    let token = fresh.get().to_owned();
                    async move { Ok(Some(token)) }.boxed_local()
                });
            match step {
                "one" => scene.query("Fresh", server_only()),
                _ => scene.query("Never", server_only()),
            }
        },
    );
    show.step("one");
    show.shows("ready Server=1");
    show.step("two");
    show.shows("ready Server=1 data-connect/unauthorized");
    assert_eq!(show.network.requests().len(), 4);
}

#[test]
fn an_operation_gives_up_at_its_timeout() {
    let mut show = Show::new("dc-timeout", no_answer, |scene, _| {
        let app = scene.data_connect.app();
        app.set_auth_token_provider(|_| std::future::pending().boxed_local());
        let scene = scene.clone();
        spawn(async move {
            let mutation = scene.data_connect.mutation("Add", &()).unwrap();
            let result = mutation.execute_within(Duration::from_secs(5)).await;
            scene.say_result(result);
        });
    });
    show.step("one");
    show.app.run_for(Duration::from_secs(6)).unwrap();
    show.shows("ready core/timeout");
}

#[test]
fn live_queries_share_one_stream_and_one_subscription() {
    let mut show = Show::new("dc-live", no_answer, |scene, step| match step {
        "one" => scene.subscribe("List", "a"),
        "two" => scene.subscribe("List", "b"),
        _ => drop(scene.held.take()),
    });
    show.step("one");
    let mut socket = show.socket();
    assert_eq!(
        socket.0.request.url,
        format!(
            "ws://127.0.0.1:19399/ws/google.firebase.dataconnect.v1.ConnectorStreamService.Connect/{SERVICE}"
        )
    );
    let hello = socket.frame();
    assert_eq!(
        hello["name"],
        format!("projects/{SERVICE}/connectors/movies")
    );
    assert!(hello["headers"]["X-Firebase-Client"].is_string());
    let subscribe = socket.frame();
    assert_eq!(subscribe["subscribe"], json!({ "operationName": "List" }));
    socket.answer(&subscribe, json!({ "n": 1 }));
    show.shows(r#"ready a Server={"n":1}"#);
    show.step("two");
    show.shows(r#"a Server={"n":1} b Cache={"n":1}"#);
    socket.answer(&subscribe, json!({ "n": 2 }));
    show.shows(r#"a Server={"n":2} b Server={"n":2}"#);
    show.step("three");
    socket.wait_closed();
    assert!(show.transport.take().is_none());
}

#[test]
fn a_connected_stream_carries_the_other_operations() {
    let mut show = Show::new("dc-carry", no_answer, |scene, step| match step {
        "one" => scene.subscribe("List", "live"),
        "two" => scene.mutate("Add"),
        _ => scene.query("List", server_only()),
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    let subscribe = socket.frame();
    show.step("two");
    let execute = socket.frame();
    assert_eq!(execute["execute"], json!({ "operationName": "Add" }));
    socket.answer(&execute, json!(7));
    show.shows("ready Server=7");
    show.step("three");
    let resume = socket.frame();
    assert_eq!(resume["resume"], json!({}));
    assert_eq!(resume["requestId"], subscribe["requestId"]);
    socket.answer(&resume, json!(8));
    show.shows("Server=8");
    show.step("two");
    let refused = socket.frame();
    socket.reply(json!({
        "error": { "requestId": refused["requestId"], "code": 16, "message": "no" }
    }));
    show.shows("data-connect/unauthorized");
    assert!(show.network.requests().is_empty());
}

#[test]
fn a_lost_stream_reconnects_and_fails_a_mutation_whose_fate_is_unknown() {
    let mut show = Show::new("dc-lost", no_answer, |scene, step| match step {
        "one" => scene.subscribe("List", "live"),
        "two" => scene.mutate("Add"),
        _ => scene.query("Get", server_only()),
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    socket.frame();
    show.step("two");
    assert!(socket.frame()["execute"].is_object());
    show.step("three");
    assert!(socket.frame()["execute"].is_object());
    socket.drop_connection();
    show.shows("ready core/network");
    assert!(show.transport.take().is_none());
    show.app.run_for(Duration::from_secs(1)).unwrap();
    let mut again = show.socket();
    again.frame();
    let subscribe = again.frame();
    assert!(subscribe["subscribe"].is_object());
    let execute = again.frame();
    assert_eq!(execute["execute"], json!({ "operationName": "Get" }));
    again.answer(&execute, json!(1));
    show.shows("core/network Server=1");
    again.answer(&subscribe, json!(2));
    show.shows("live Server=2");
}

#[test]
fn a_stream_that_never_connects_gives_up() {
    let mut show = Show::new("dc-give-up", no_answer, |scene, _| {
        scene.subscribe("List", "live");
    });
    show.step("one");
    for _ in 0..11 {
        let opened = Show::eventually("a socket", || show.transport.take());
        opened.driver.fail("core/network", "refused");
        std::thread::sleep(Duration::from_millis(50));
        show.app.run_for(Duration::from_secs(31)).unwrap();
    }
    show.shows("ready live core/network");
    assert!(show.transport.take().is_none());
}

#[test]
fn a_live_query_survives_an_answer_with_errors_and_ends_when_the_server_says_so() {
    let mut show = Show::new("dc-errors", no_answer, |scene, _| {
        scene.subscribe("List", "live");
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    let id = socket.frame()["requestId"].clone();
    socket.reply(json!({ "requestId": id, "data": null, "errors": [{ "message": "no" }] }));
    show.shows("live data-connect/partial-error");
    socket.reply(json!({ "requestId": id, "data": 1 }));
    show.shows("live Server=1");
    socket.reply(json!({ "requestId": id, "cancelled": true }));
    show.shows("live core/cancelled");
    socket.wait_closed();
}

#[test]
fn a_connection_the_server_refuses_fails_everything_on_it() {
    let mut show = Show::new("dc-refused", no_answer, |scene, _| {
        scene.subscribe("List", "live");
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    socket.frame();
    socket.reply(json!({ "error": { "code": 3, "message": "no such service" } }));
    show.shows("ready live data-connect/other");
}

#[test]
fn a_refreshed_token_is_sent_on_and_another_user_means_another_connection() {
    let mut show = Show::new("dc-tokens", no_answer, |scene, step| match step {
        "one" => {
            scene.sign_in(U1);
            scene.subscribe("List", "live");
        }
        "two" => scene.sign_in(U1_AGAIN),
        _ => scene.sign_in(U2),
    });
    show.step("one");
    let mut socket = show.socket();
    assert_eq!(socket.frame()["headers"]["X-Firebase-Auth-Token"], U1);
    socket.frame();
    show.step("two");
    let refresh = socket.frame();
    assert_eq!(refresh["headers"]["X-Firebase-Auth-Token"], U1_AGAIN);
    assert_eq!(refresh.as_object().unwrap().len(), 2);
    show.step("three");
    socket.wait_closed();
    let mut next = show.socket();
    assert_eq!(next.frame()["headers"]["X-Firebase-Auth-Token"], U2);
    assert!(next.frame()["subscribe"].is_object());
}

#[test]
fn a_live_query_ends_with_the_app() {
    let mut show = Show::new("dc-deleted", no_answer, |scene, step| match step {
        "one" => scene.subscribe("List", "live"),
        "two" => delete_app(scene.data_connect.app()),
        "three" => scene.subscribe("Other", "late"),
        _ => scene.query("List", server_only()),
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    show.step("two");
    show.shows("ready live core/app-deleted");
    socket.wait_closed();
    show.step("three");
    show.shows("late core/app-deleted");
    show.step("four");
    show.shows("late core/app-deleted core/app-deleted");
}

#[test]
fn the_cache_answers_until_its_time_is_up() {
    let mut show = Show::new(
        "dc-cache",
        |_| (200, json!({ "data": { "n": 1 } })),
        |scene, step| match step {
            "one" => scene.query("List", cache_only()),
            "two" => scene.query("List", QueryOptions::default()),
            _ => scene.query("List", server_only()),
        },
    );
    show.step("one");
    show.shows("ready data-connect/cache-miss");
    show.step("two");
    show.shows(r#"data-connect/cache-miss Server={"n":1}"#);
    show.step("two");
    show.shows(r#"Server={"n":1} Cache={"n":1}"#);
    show.step("three");
    show.shows(r#"Cache={"n":1} Server={"n":1}"#);
    show.step("one");
    show.shows(r#"Server={"n":1} Cache={"n":1}"#);
    assert_eq!(show.network.requests().len(), 2);
}

#[test]
fn a_live_query_hears_of_an_entity_another_query_changed() {
    let mut show = Show::new("dc-entities", no_answer, |scene, step| match step {
        "one" => scene.subscribe("Movie", "live"),
        _ => scene.query("Other", server_only()),
    });
    show.step("one");
    let mut socket = show.socket();
    socket.frame();
    let subscribe = socket.frame();
    let answer = |frame: &Value, title: &str| {
        json!({
            "requestId": frame["requestId"],
            "data": { "movie": { "title": title } },
            "extensions": { "dataConnect": [{ "path": ["movie"], "entityId": "m1" }], "ttl": 600 },
        })
    };
    socket.reply(answer(&subscribe, "Alien"));
    show.shows(r#"live Server={"movie":{"title":"Alien"}}"#);
    show.step("two");
    let execute = socket.frame();
    socket.reply(answer(&execute, "Aliens"));
    show.shows(r#"live Cache={"movie":{"title":"Aliens"}} Server={"movie":{"title":"Aliens"}}"#);
}
