#![cfg(not(target_arch = "wasm32"))]

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nsh_core::{JsonValue, platform::HttpRequest, prelude::*};
use nsh_engine::{Clock, EngineConfig, Network, Root};
use nsh_firebase_core::{FirebaseOptions, initialize_app, lock};
use nsh_firebase_database::{
    ListenerOptions, force_long_polling, get_database, go_offline, on_value, r#ref, set,
};
use nsh_testing::{Headless, StubHandler, StubNetwork, StubReply, StubResponse, StubRoute};
use serde_json::json;

#[component]
fn PollApp() -> impl IntoElement {
    let app = initialize_app(FirebaseOptions::demo(), "long-poll").unwrap();
    let db = get_database(&app, None);
    let line = signal(String::new());
    let todo = r#ref(&db, "todo");
    let offline = Arc::clone(&db);
    view()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("go")
                .on_press(move || {
                    force_long_polling().unwrap();
                    let todo = todo.clone();
                    let heard = move |snapshot: nsh_firebase_database::DataSnapshot| {
                        line.set(format!("value {}", snapshot.val()));
                    };
                    std::mem::forget(on_value(&todo, heard, ListenerOptions::default()).unwrap());
                    spawn(async move {
                        let written = set(&todo, "é".repeat(2_000)).await.is_ok();
                        line.set(format!("written {written}"));
                    });
                })
                .child(text("go")),
        )
        .child(
            view()
                .test_id("offline")
                .on_press(move || go_offline(&offline).unwrap())
                .child(text("offline")),
        )
}

#[derive(Default)]
struct Served {
    data: String,
    left: usize,
    packet: u64,
    heard: Vec<JsonValue>,
}

fn script(packet: u64, messages: &[JsonValue]) -> String {
    format!("pRTLPCB({packet},{});", json!(messages))
}

fn server(served: Arc<Mutex<Served>>) -> StubHandler {
    Arc::new(move |request: HttpRequest, reply: StubReply| {
        let mut response = StubResponse::default();
        response.status = 200;
        let param = |name: &str| {
            request
                .url
                .split_once(&format!("&{name}="))
                .map(|(_, rest)| rest.split('&').next().unwrap_or_default().to_owned())
        };
        let mut served = lock(&served);
        if param("start").is_some() {
            let hello = json!({ "t": "c", "d": { "t": "h", "d": {
                "ts": 1_767_258_000_000_i64, "v": "5", "h": "127.0.0.1:19000", "s": "s"
            } } });
            served.packet = 1;
            response.body =
                format!("pLPCommand('start','1','pw');{}", script(0, &[hello])).into_bytes();
        } else if let (Some(total), Some(data)) = (param("ts0"), param("d0")) {
            if served.left == 0 {
                served.left = total.parse().unwrap();
            }
            served.data.push_str(&data);
            served.left -= 1;
            response.body = b"<!-- -->".to_vec();
            if served.left == 0 {
                let data = std::mem::take(&mut served.data);
                let text = URL_SAFE_NO_PAD.decode(data).unwrap();
                let message: JsonValue = serde_json::from_slice(&text).unwrap();
                let request = message["d"].clone();
                let ok =
                    json!({ "t": "d", "d": { "r": request["r"], "b": { "s": "ok", "d": {} } } });
                let pushed = json!({ "t": "d", "d": { "a": "d", "b": { "p": "todo", "d": 5 } } });
                let messages = if request["a"] == "q" {
                    vec![pushed, ok]
                } else {
                    vec![ok]
                };
                response.body = script(served.packet, &messages).into_bytes();
                served.packet += 1;
                served.heard.push(request);
            }
        } else {
            response.open = true;
        }
        drop(served);
        reply.send(response);
    })
}

#[test]
fn long_polling_carries_the_same_messages_as_the_socket() {
    let served = Arc::new(Mutex::new(Served::default()));
    let network = Arc::new(StubNetwork::new(vec![(
        "GET http://127.0.0.1:19000/.lp?*".to_owned(),
        StubRoute::Handler(server(Arc::clone(&served))),
    )]));
    let mut config = EngineConfig::new(Root::of::<PollApp>());
    config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    config.network = Some(Arc::clone(&network) as Arc<dyn Network>);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:go").unwrap();
    app.press("id:go").unwrap();
    app.wait_for("text:written true").unwrap();
    let heard = lock(&served).heard.clone();
    assert_eq!(heard[0]["a"], "q");
    assert_eq!(heard[1]["a"], "p");
    assert_eq!(heard[1]["b"]["d"], "é".repeat(2_000));
    app.press("id:offline").unwrap();
    app.run_for(Duration::from_millis(50)).unwrap();
    let requests = network.requests();
    assert!(
        requests[0]
            .url
            .starts_with("http://127.0.0.1:19000/.lp?v=5&start=t&ser=")
    );
    assert!(
        requests
            .iter()
            .any(|request| request.url.contains("disconn=t"))
    );
}
