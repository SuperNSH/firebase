use std::{
    fs,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
};

use nsh_core::{
    platform::{HttpBody, HttpRequest},
    prelude::*,
};
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_ai::{
    AI, AIError, GenerativeModel, ModelParams, RequestOptions, get_generative_model,
};
use nsh_firebase_core::{FirebaseApp, FirebaseOptions, initialize_app};
use nsh_testing::{Headless, StubNetwork, StubReply, StubResponse, StubRoute};
use serde::de::DeserializeOwned;
use serde_json::{Value as JsonValue, json};

static APPS: AtomicU32 = AtomicU32::new(0);

pub fn demo_app_with(options: FirebaseOptions) -> Arc<FirebaseApp> {
    let name = format!("ai-{}", APPS.fetch_add(1, Ordering::SeqCst));
    initialize_app(options, &name).unwrap()
}

pub fn demo_app() -> Arc<FirebaseApp> {
    demo_app_with(FirebaseOptions::demo())
}

pub fn gemini() -> GenerativeModel {
    let params = ModelParams {
        model: "gemini-x".to_owned(),
        ..ModelParams::default()
    };
    get_generative_model(
        &AI::google_ai(&demo_app()),
        params,
        RequestOptions::default(),
    )
    .unwrap()
}

pub fn vectors(name: &str) -> JsonValue {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/engine-vectors/ai")
        .join(name)
        .with_extension("json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

pub fn list(value: &JsonValue) -> &[JsonValue] {
    value.as_array().unwrap()
}

pub fn name_of(vector: &JsonValue) -> &str {
    vector["name"].as_str().unwrap()
}

pub fn read<T: DeserializeOwned>(value: &JsonValue) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

pub fn read_or_default<T: DeserializeOwned + Default>(value: &JsonValue) -> T {
    if value.is_null() {
        T::default()
    } else {
        read(value)
    }
}

pub fn ai_of(vector: &JsonValue) -> AI {
    let app = demo_app();
    match vector["backend"].as_str().unwrap() {
        "googleAI" => AI::google_ai(&app),
        _ => AI::agent_platform(&app, vector["location"].as_str()),
    }
}

pub fn code_of<T>(result: Result<T, AIError>) -> Option<String> {
    result.err().map(|error| error.code)
}

pub fn candidate(parts: JsonValue) -> JsonValue {
    json!({ "candidates": [{ "content": { "role": "model", "parts": parts } }] })
}

pub fn reply(status: u16, body: &JsonValue) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = match body {
        JsonValue::String(text) => text.clone().into_bytes(),
        body => body.to_string().into_bytes(),
    };
    response
}

pub fn said(text: &str) -> StubResponse {
    reply(200, &candidate(json!([{ "text": text }])))
}

pub fn offline() -> StubResponse {
    let mut response = StubResponse::default();
    response.error = Some("offline".to_owned());
    response
}

pub struct Sent {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: JsonValue,
}

impl Sent {
    fn of(request: HttpRequest) -> Self {
        let body = match request.body {
            HttpBody::Bytes(bytes) => serde_json::from_slice(&bytes).unwrap(),
            _ => JsonValue::Null,
        };
        Self {
            url: request.url,
            headers: request.headers,
            body,
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }
}

type Scenario = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()>>> + Send>;

static TURN: Mutex<()> = Mutex::new(());
static NEXT: Mutex<Option<Scenario>> = Mutex::new(None);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[component]
fn ScenarioApp() -> impl IntoElement {
    let line = signal("running".to_owned());
    if let Some(scenario) = locked(&NEXT).take() {
        spawn(async move {
            scenario().await;
            line.set("done".to_owned());
        });
    }
    text(move || line.get())
}

pub fn run<F, R>(replies: Vec<StubResponse>, scenario: F) -> (R::Output, Vec<Sent>)
where
    F: FnOnce() -> R + Send + 'static,
    R: Future<Output: Send> + 'static,
{
    let _turn = locked(&TURN);
    let (sender, receiver) = mpsc::channel();
    *locked(&NEXT) = Some(Box::new(move || {
        Box::pin(async move {
            let _ = sender.send(scenario().await);
        })
    }));
    let left = Mutex::new(replies.into_iter());
    let answer = move |_: HttpRequest, to: StubReply| {
        to.send(locked(&left).next().unwrap_or_else(offline));
    };
    let anywhere = "POST https://*".to_owned();
    let network = Arc::new(StubNetwork::new([(
        anywhere,
        StubRoute::Handler(Arc::new(answer)),
    )]));
    let mut config = EngineConfig::new(Root::of::<ScenarioApp>());
    config.network = Some(network.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:done").unwrap();
    let sent = network.requests().into_iter().map(Sent::of).collect();
    (receiver.recv().unwrap(), sent)
}
