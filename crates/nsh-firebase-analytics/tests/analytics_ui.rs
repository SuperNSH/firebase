use std::{sync::Arc, time::Duration};

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_analytics::{
    Analytics, AnalyticsConfig, CollectorTransport, ManualClock, MemoryStorage,
};
use nsh_firebase_core::initialize_app;
use nsh_testing::{Headless, MemoryStorage as MemoryEntries, StubNetwork, StubResponse};
use serde_json::json;

const COLLECTOR: &str = "http://127.0.0.1:18742";

fn start(root: Root, network: StubNetwork) -> Headless {
    start_with(root, Arc::new(network), MemoryEntries::new([]))
}

fn start_with(root: Root, network: Arc<StubNetwork>, storage: Arc<MemoryEntries>) -> Headless {
    let mut config = EngineConfig::new(root);
    config.clock =
        Clock::manual(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    config.network = Some(network);
    config.storage = Some(storage);
    Headless::start(config).unwrap()
}

fn collector_response() -> StubResponse {
    let mut response = StubResponse::default();
    response.status = 200;
    response.body = b"{}".to_vec();
    response
}

fn collector_error() -> StubResponse {
    let mut response = StubResponse::default();
    response.error = Some("connection refused".to_owned());
    response
}

#[component]
fn CollectorApp() -> impl IntoElement {
    let line = signal(String::new());
    let app = initialize_app(nsh_firebase_core::FirebaseOptions::demo(), "collector-ui").unwrap();
    let analytics = Arc::new(
        Analytics::with_parts(
            &app,
            Arc::new(CollectorTransport::new(COLLECTOR)),
            Arc::new(ManualClock::new(0)),
            Arc::new(MemoryStorage::new()),
            AnalyticsConfig::default(),
        )
        .unwrap(),
    );
    let (log_analytics, log_line) = (Arc::clone(&analytics), line);
    let (flush_analytics, flush_line) = (Arc::clone(&analytics), line);
    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("log")
                .on_press(move || {
                    log_analytics
                        .log_event("collector_event", Some(json!({ "source": "ui" })))
                        .unwrap();
                    log_analytics
                        .set_user_property("tier", json!("pure"))
                        .unwrap();
                    log_line.set(format!("pending {}", log_analytics.pending()));
                })
                .child(text("log")),
        )
        .child(
            view()
                .test_id("flush")
                .on_press(move || {
                    let (analytics, line) = (Arc::clone(&flush_analytics), flush_line);
                    spawn(async move {
                        match analytics.flush().await {
                            Ok(()) => line.set(format!("sent, pending {}", analytics.pending())),
                            Err(error) => line.set(format!("failed: {error}")),
                        }
                    });
                })
                .child(text("flush")),
        )
}

#[test]
fn the_collector_transport_posts_through_the_engine() {
    let network = StubNetwork::new([(format!("POST {COLLECTOR}/collect"), collector_response())]);
    let mut app = start(Root::of::<CollectorApp>(), network);
    app.wait_for("text:").unwrap();
    app.press("id:log").unwrap();
    app.wait_for("text:pending 1").unwrap();
    app.press("id:flush").unwrap();
    app.wait_for("text:sent, pending 0").unwrap();
}

#[test]
fn a_refused_collector_send_fails_with_the_events_still_queued() {
    let network = StubNetwork::new([(format!("POST {COLLECTOR}/collect"), collector_error())]);
    let mut app = start(Root::of::<CollectorApp>(), network);
    app.wait_for("text:").unwrap();
    app.press("id:log").unwrap();
    app.press("id:flush").unwrap();
    app.wait_for("text:failed: core/network: connection refused")
        .unwrap();
    app.press("id:log").unwrap();
    app.wait_for("text:pending 2").unwrap();
}

#[component]
fn PersistentApp() -> impl IntoElement {
    let app = initialize_app(nsh_firebase_core::FirebaseOptions::demo(), "persistent-ui").unwrap();
    let analytics = Analytics::with_collector(&app, COLLECTOR, AnalyticsConfig::default()).unwrap();
    view().flex_1().child(text("ready")).child(
        view()
            .test_id("log")
            .on_press(move || analytics.log_event("collector_event", None).unwrap())
            .child(text("log")),
    )
}

fn collected(storage: &Arc<MemoryEntries>) -> serde_json::Value {
    let network = Arc::new(StubNetwork::new([(
        format!("POST {COLLECTOR}/collect"),
        collector_response(),
    )]));
    let root = Root::of::<PersistentApp>();
    let mut app = start_with(root, Arc::clone(&network), Arc::clone(storage));
    app.wait_for("text:ready").unwrap();
    app.press("id:log").unwrap();
    assert!(network.requests().is_empty());
    app.run_for(Duration::from_secs(11)).unwrap();
    let requests = network.requests();
    assert_eq!(
        requests.len(),
        1,
        "the queue sends itself after the interval"
    );
    let nsh_core::platform::HttpBody::Bytes(body) = &requests[0].body else {
        panic!("the collector request carries bytes");
    };
    serde_json::from_slice(body).unwrap()
}

#[test]
fn the_collector_sees_one_client_id_across_restarts() {
    let storage = MemoryEntries::new([]);
    let first = collected(&storage);
    let second = collected(&storage);
    assert!(first["client_id"].as_str().is_some_and(|id| id.len() == 36));
    assert_eq!(first["client_id"], second["client_id"]);
    let other = collected(&MemoryEntries::new([]));
    assert_ne!(first["client_id"], other["client_id"]);
}
