use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

use nsh_core::{element::IntoElement, prelude::*};
use nsh_engine::{Clock, EngineConfig, Network, Root};
use nsh_firebase_core::{FirebaseError, lock};
use nsh_testing::Headless;
use serde_json::Value as JsonValue;

pub const T0_SECS: u64 = 1_767_258_000;
const CAPABILITIES: &str = r#"{ "network": { "hosts": ["*"] }, "host": true }"#;

pub type Outcome = Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>>>>;
pub type Scenario = fn() -> Outcome;

static SCENARIO: Mutex<Option<Scenario>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());

#[component]
fn ScenarioApp() -> impl IntoElement {
    let run = lock(&SCENARIO).take().expect("a scenario to run");
    let line = signal("running".to_owned());
    spawn(async move {
        line.set(match run().await {
            Ok(value) => format!("done {value}"),
            Err(error) => format!("failed {error}"),
        });
    });
    view().flex_1().child(text(move || line.get()))
}

pub struct Running {
    pub app: Headless,
    _turn: MutexGuard<'static, ()>,
}

pub fn start(scenario: Scenario, network: Arc<dyn Network>, manual_clock: bool) -> Running {
    let turn = lock(&TURN);
    *lock(&SCENARIO) = Some(scenario);
    let root = Root::of::<ScenarioApp>().capabilities_json(CAPABILITIES);
    let mut config = EngineConfig::new(root);
    if manual_clock {
        config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(T0_SECS));
    }
    config.network = Some(network);
    let mut app = Headless::start(config).unwrap();
    app.first_render().unwrap();
    Running { app, _turn: turn }
}

impl Running {
    pub fn outcome(mut self) -> JsonValue {
        self.app
            .wait_for_within("text:/^(done|failed) /", Duration::from_secs(30))
            .unwrap();
        let texts = self.app.screen().texts();
        let line = texts
            .iter()
            .find(|text| text.starts_with("done ") || text.starts_with("failed "))
            .unwrap();
        match line.strip_prefix("done ") {
            Some(value) => serde_json::from_str(value).unwrap(),
            None => panic!("{line}"),
        }
    }
}
