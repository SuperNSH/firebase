#![cfg(not(target_arch = "wasm32"))]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use nsh_core::{
    JsonValue,
    prelude::*,
    storage::{StorageBackend, StorageChange},
};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{
    FirebaseOptions, Subscription, delete_app, initialize_app, lock,
    stream::{Opened, ScriptedTransport, SocketMessage, StreamEvent},
};
use nsh_firebase_database::{
    Database, DatabaseReference, FirebaseList, FirebaseListOptions, FirebaseSortedList,
    ListenerOptions, TransactionOptions, end_at, get, get_server_time, go_offline, go_online,
    increment, keep_synced, limit_to_last, off, on_child_added, on_disconnect, on_value,
    order_by_child, push, query, r#ref, ref_from_url, run_transaction, set,
    set_persistence_enabled, set_priority, set_with_priority, start_at, update,
};
use nsh_testing::Headless;
use serde_json::json;

static SOCKETS: Mutex<Vec<(String, Arc<ScriptedTransport>)>> = Mutex::new(Vec::new());

static STARTING: Mutex<()> = Mutex::new(());
static CASE: Mutex<&str> = Mutex::new("");

thread_local! {
    static KEPT: RefCell<Vec<Subscription>> = RefCell::default();
}

fn keep(subscription: Subscription) {
    KEPT.with_borrow_mut(|kept| kept.push(subscription));
}

fn sockets(case: &str) -> Arc<ScriptedTransport> {
    let mut known = SOCKETS.lock().unwrap();
    if let Some((_, transport)) = known.iter().find(|(name, _)| name == case) {
        return Arc::clone(transport);
    }
    let transport = Arc::new(ScriptedTransport::new());
    known.push((case.to_owned(), Arc::clone(&transport)));
    transport
}

type Line = Signal<String>;
type Work = fn(DatabaseReference, Line) -> Pin<Box<dyn Future<Output = ()>>>;

fn show(line: Line, text: impl std::fmt::Display) {
    let before = line.get_untracked();
    let gap = if before.is_empty() { "" } else { " | " };
    line.set(format!("{before}{gap}{text}"));
}

fn outcome<T>(result: Result<T, nsh_firebase_core::FirebaseError>) -> String {
    result.map_or_else(|error| error.code, |_| "ok".to_owned())
}

fn button(id: &'static str, press: impl Fn() + 'static) -> impl IntoElement {
    view().test_id(id).on_press(press).child(text(id))
}

fn writes(db: &Arc<Database>, line: Line) -> impl IntoElement {
    let todo = db.r#ref("todo");
    let run = move |work: Work| {
        let todo = todo.clone();
        move || {
            spawn(work(todo.clone(), line));
        }
    };
    view()
        .child(button(
            "set",
            run(|todo, line| {
                Box::pin(async move {
                    show(
                        line,
                        format!("set {}", outcome(set(&todo, json!({ "a": 1 })).await)),
                    );
                })
            }),
        ))
        .child(button(
            "update",
            run(|todo, line| {
                Box::pin(async move {
                    show(
                        line,
                        format!("update {}", outcome(update(&todo, json!({ "b": 2 })).await)),
                    );
                })
            }),
        ))
        .child(button(
            "bad",
            run(|todo, line| {
                Box::pin(async move {
                    show(line, outcome(set(&todo.child("a.b"), 1).await));
                    show(line, outcome(set(&todo, json!({ "x/y": 1 })).await));
                    show(line, outcome(set_priority(&todo, true).await));
                    show(line, outcome(increment(f64::NAN)));
                })
            }),
        ))
        .child(button(
            "priority",
            run(|todo, line| {
                Box::pin(async move {
                    show(line, outcome(set_with_priority(&todo, "x", 3).await));
                })
            }),
        ))
        .child(button(
            "transaction",
            run(|todo, line| {
                Box::pin(async move {
                    let count = |current: Option<&JsonValue>| {
                        Some(json!(current.and_then(JsonValue::as_i64).unwrap_or(0) + 1))
                    };
                    match run_transaction(&todo, count, TransactionOptions::default()).await {
                        Ok(done) => {
                            show(line, format!("{} {}", done.committed, done.snapshot.val()))
                        }
                        Err(error) => show(line, error.code),
                    }
                })
            }),
        ))
        .child(button(
            "persist",
            run(|todo, line| {
                Box::pin(async move {
                    let enabled = set_persistence_enabled(todo.database(), true).await;
                    show(line, format!("persist {}", outcome(enabled)));
                })
            }),
        ))
        .child(button(
            "forget",
            run(|todo, line| {
                Box::pin(async move {
                    let disabled = set_persistence_enabled(todo.database(), false).await;
                    show(line, format!("forget {}", outcome(disabled)));
                })
            }),
        ))
        .child(button(
            "presence",
            run(|todo, line| {
                Box::pin(async move {
                    show(line, outcome(on_disconnect(&todo).set("gone").await));
                })
            }),
        ))
        .child(button(
            "get",
            run(|todo, line| {
                Box::pin(async move {
                    match get(&todo).await {
                        Ok(snapshot) => show(line, snapshot.val()),
                        Err(error) => show(line, error.code),
                    }
                })
            }),
        ))
        .child(button(
            "legacy",
            run(|todo, line| {
                Box::pin(async move {
                    show(line, outcome(todo.set(&json!(1)).await));
                })
            }),
        ))
        .child(button(
            "push",
            run(|todo, line| {
                Box::pin(async move {
                    let pushed = push(&todo, Some(json!(1))).unwrap();
                    let key = pushed.key().unwrap_or_default();
                    let saved = pushed.await.unwrap();
                    show(
                        line,
                        format!("pushed {} {}", key.len(), saved.key() == Some(key)),
                    );
                })
            }),
        ))
}

#[component]
fn SocketApp() -> impl IntoElement {
    let case = *lock(&CASE);
    let app = initialize_app(FirebaseOptions::demo(), case).unwrap();
    let db = Database::with_sockets(&app, None, sockets(case));
    let line: Line = signal(String::new());
    let todo = r#ref(&db, "todo");
    let (listened, listed, sorted) = (todo.clone(), todo.clone(), todo.clone());
    let (offline, online, stopped, synced) =
        (Arc::clone(&db), Arc::clone(&db), todo.clone(), todo.clone());
    let (signed, timed, deleted) = (Arc::clone(&db), Arc::clone(&db), Arc::clone(&app));
    view()
        .child(text(move || format!("[{}]", line.get())))
        .child(writes(&db, line))
        .child(button("listen", move || {
            let options = ListenerOptions::default().on_cancel(move |error| show(line, error.code));
            keep(
                on_value(
                    &listened,
                    move |snapshot| show(line, snapshot.val()),
                    options,
                )
                .unwrap(),
            );
        }))
        .child(button("once", move || {
            let options = ListenerOptions::default().only_once();
            let added = move |snapshot: nsh_firebase_database::DataSnapshot, _: Option<String>| {
                show(line, snapshot.key().unwrap_or_default());
            };
            keep(on_child_added(&todo, added, options).unwrap());
        }))
        .child(button("off", move || off(&stopped, None).unwrap()))
        .child(button("sync", move || keep_synced(&synced, true).unwrap()))
        .child(button("offline", move || go_offline(&offline).unwrap()))
        .child(button("online", move || go_online(&online).unwrap()))
        .child(button("sign-in", move || {
            signed.set_auth_token(Some("token-1".to_owned()))
        }))
        .child(button("time", move || {
            let millis = get_server_time(&timed).unwrap();
            show(line, millis as i64);
        }))
        .child(button("delete", move || delete_app(&deleted)))
        .child(button("list", move || {
            let options = FirebaseListOptions {
                on_child_added: Some(Box::new(move |index, child| {
                    show(
                        line,
                        format!("+{index} {}", child.key().unwrap_or_default()),
                    );
                })),
                on_child_removed: Some(Box::new(move |index, child| {
                    show(
                        line,
                        format!("-{index} {}", child.key().unwrap_or_default()),
                    );
                })),
                on_child_moved: Some(Box::new(move |from, to, _| {
                    show(line, format!("{from}>{to}"));
                })),
                ..FirebaseListOptions::default()
            };
            let ordered = query(&listed, [order_by_child("n")]).unwrap();
            let list = FirebaseList::new(&ordered, options).unwrap();
            std::mem::forget(list);
        }))
        .child(button("sorted", move || {
            let options = FirebaseListOptions {
                on_child_added: Some(Box::new(move |index, child| {
                    show(
                        line,
                        format!("+{index} {}", child.key().unwrap_or_default()),
                    );
                })),
                ..FirebaseListOptions::default()
            };
            let down =
                |a: &nsh_firebase_database::DataSnapshot,
                 b: &nsh_firebase_database::DataSnapshot| b.key().cmp(&a.key());
            std::mem::forget(FirebaseSortedList::new(&sorted, down, options).unwrap());
        }))
}

struct Page {
    app: Headless,
    case: &'static str,
}

struct Server(Opened);

#[derive(Default)]
struct Disk(Mutex<BTreeMap<String, String>>);

impl Disk {
    fn keys(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().cloned().collect()
    }
}

impl StorageBackend for Disk {
    fn load(&self) -> Result<BTreeMap<String, String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn write(&self, change: StorageChange) -> Result<(), String> {
        let mut entries = self.0.lock().unwrap();
        match change {
            StorageChange::Set(key, value) => drop(entries.insert(key, value)),
            StorageChange::Remove(key) => drop(entries.remove(&key)),
            StorageChange::Clear => entries.clear(),
        }
        Ok(())
    }
}

impl Page {
    fn open(case: &'static str) -> Self {
        Self::open_on(case, Arc::default())
    }

    fn open_on(case: &'static str, disk: Arc<Disk>) -> Self {
        let _starting = lock(&STARTING);
        *lock(&CASE) = case;
        let mut config = EngineConfig::new(Root::of::<SocketApp>());
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000);
        config.clock = Clock::manual(start);
        config.storage = Some(disk);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:listen").unwrap();
        Self { app, case }
    }

    fn press(&mut self, id: &str) {
        self.app.press(&format!("id:{id}")).unwrap();
    }

    fn wait(&mut self, line: &str) {
        self.app.wait_for(&format!("text:[{line}]")).unwrap();
    }

    fn run(&mut self, millis: u64) {
        self.app.run_for(Duration::from_millis(millis)).unwrap();
    }

    fn opened(&mut self) -> Option<Server> {
        for _ in 0..20 {
            if let Some(opened) = sockets(self.case).take() {
                return Some(Server(opened));
            }
            self.run(1);
        }
        None
    }

    fn server(&mut self) -> Server {
        self.opened().expect("a socket opened")
    }

    fn connected(&mut self) -> Server {
        let server = self.server();
        server.shake();
        self.run(1);
        server
    }
}

impl Server {
    fn shake(&self) {
        self.say(json!({ "t": "c", "d": { "t": "h", "d": {
            "ts": 1_767_258_000_000_i64, "v": "5", "h": "127.0.0.1:19000", "s": "s"
        } } }));
    }

    fn say(&self, message: JsonValue) {
        self.0.driver.emit(StreamEvent::Text(message.to_string()));
    }

    fn answer(&self, request: u64, status: &str, data: JsonValue) {
        self.say(json!({ "t": "d", "d": { "r": request, "b": { "s": status, "d": data } } }));
    }

    fn data(&self, path: &str, data: JsonValue) {
        self.say(json!({ "t": "d", "d": { "a": "d", "b": { "p": path, "d": data } } }));
    }

    fn vanish(&self) {
        self.0.driver.emit(StreamEvent::Closed {
            code: 1006,
            reason: String::new(),
        });
    }

    fn heard(&mut self) -> Vec<JsonValue> {
        let mut heard = Vec::new();
        loop {
            let next = std::pin::pin!(self.0.driver.next_message());
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            let std::task::Poll::Ready(Some(SocketMessage::Text(text))) = next.poll(&mut cx) else {
                return heard;
            };
            let message: JsonValue = serde_json::from_str(&text).unwrap();
            heard.push(message["d"].clone());
        }
    }
}

#[test]
fn a_listener_opens_one_socket_and_hears_each_change() {
    let mut page = Page::open("wire-listen");
    page.press("listen");
    let mut server = page.connected();
    assert_eq!(server.0.request.url, "ws://127.0.0.1:19000/.ws?v=5");
    let listen = json!({ "r": 1, "a": "q", "b": { "p": "/todo", "h": "" } });
    assert_eq!(server.heard(), [listen]);
    server.data("todo", json!({ "a": 1 }));
    server.answer(1, "ok", json!({}));
    page.wait(r#"{"a":1}"#);
    server.data("todo/a", json!(2));
    page.wait(r#"{"a":1} | {"a":2}"#);
    page.press("off");
    let quiet = json!({ "r": 2, "a": "n", "b": { "p": "/todo" } });
    page.run(1);
    assert_eq!(server.heard(), [quiet]);
    server.data("todo/a", json!(3));
    page.run(10);
    page.wait(r#"{"a":1} | {"a":2}"#);
    assert!(page.opened().is_none());
}

#[test]
fn a_dropped_socket_is_opened_again_and_the_listener_with_it() {
    let mut page = Page::open("wire-drop");
    page.press("listen");
    let server = page.connected();
    server.data("todo", json!(1));
    server.answer(1, "ok", json!({}));
    page.wait("1");
    server.vanish();
    page.run(1_100);
    let mut again = page.connected();
    let heard = again.heard();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0]["a"], "q");
    assert_eq!(heard[0]["b"]["h"], "YPVfR2bXt/lcDjiQZ8pOkAd3qkQ=");
}

#[test]
fn a_refused_listener_hears_why_once() {
    let mut page = Page::open("wire-refused");
    page.press("listen");
    let server = page.connected();
    server.answer(1, "permission_denied", json!("Permission denied"));
    page.wait("database/permission-denied");
}

#[test]
fn what_was_written_offline_is_there_when_the_app_opens_again() {
    let disk: Arc<Disk> = Arc::default();
    let mut page = Page::open_on("wire-disk-first", Arc::clone(&disk));
    page.press("persist");
    page.press("offline");
    page.press("set");
    page.run(1_000);
    let keys = disk.keys();
    assert_eq!(keys.len(), 1, "{keys:?}");
    assert!(keys[0].starts_with("nsh.firebase.database."));
    let saved = disk.0.lock().unwrap().remove(&keys[0]).unwrap();
    let renamed = keys[0].replace("wire-disk-first", "wire-disk-second");
    // why: NSH reads a storage backend once and shares its entries with every engine on it.
    let copied: Arc<Disk> = Arc::default();
    copied.0.lock().unwrap().insert(renamed, saved);
    let mut again = Page::open_on("wire-disk-second", Arc::clone(&copied));
    again.press("persist");
    again.press("offline");
    again.press("listen");
    again.wait(r#"persist ok | {"a":1}"#);
    again.press("forget");
    again.wait(r#"persist ok | {"a":1} | forget ok"#);
    assert!(copied.keys().is_empty());
}

#[test]
fn a_listener_held_past_the_end_of_its_app_is_dropped_quietly() {
    let mut page = Page::open("wire-held");
    page.press("persist");
    page.wait("persist ok");
    page.press("listen");
}

#[test]
fn a_write_made_offline_shows_at_once_and_lands_after_the_connection() {
    let mut page = Page::open("wire-offline");
    page.press("offline");
    page.press("listen");
    page.press("set");
    page.wait(r#"{"a":1}"#);
    assert!(page.opened().is_none());
    page.press("online");
    let mut server = page.connected();
    let heard = server.heard();
    let actions: Vec<&str> = heard
        .iter()
        .filter_map(|known| known["a"].as_str())
        .collect();
    assert_eq!(actions, ["q", "p"]);
    server.data("todo", json!({ "a": 1 }));
    server.answer(1, "ok", json!({}));
    server.answer(2, "ok", json!(""));
    page.wait(r#"{"a":1} | set ok"#);
}

#[test]
fn writes_send_what_the_protocol_names() {
    let mut page = Page::open("wire-writes");
    page.press("update");
    let mut server = page.connected();
    let merge = json!({ "r": 1, "a": "m", "b": { "p": "/todo", "d": { "b": 2 } } });
    assert_eq!(server.heard(), [merge]);
    page.press("priority");
    page.run(1);
    let set =
        json!({ "r": 2, "a": "p", "b": { "p": "/todo", "d": { ".value": "x", ".priority": 3 } } });
    assert_eq!(server.heard(), [set]);
    page.press("presence");
    page.run(1);
    let presence = json!({ "r": 3, "a": "o", "b": { "p": "/todo", "d": "gone" } });
    assert_eq!(server.heard(), [presence]);
    server.answer(1, "ok", json!(""));
    page.wait("update ok");
    server.answer(2, "permission_denied", json!(""));
    server.answer(3, "ok", json!(""));
    page.wait("update ok | database/permission-denied | ok");
}

#[test]
fn a_bad_path_or_value_fails_before_the_network() {
    let mut page = Page::open("wire-bad");
    page.press("bad");
    page.wait(&["database/invalid-argument"; 4].join(" | "));
    assert!(page.opened().is_none());
}

#[test]
fn a_transaction_runs_on_the_value_the_server_has() {
    let mut page = Page::open("wire-transaction");
    page.press("transaction");
    let server = page.connected();
    server.data("todo", json!(5));
    server.answer(1, "ok", json!({}));
    server.answer(2, "datastale", json!(""));
    page.run(1);
    server.data("todo", json!(6));
    server.answer(3, "ok", json!(""));
    page.wait("true 6");
}

#[test]
fn a_get_offline_fails_as_unavailable_after_a_wait() {
    let mut page = Page::open("wire-get");
    page.press("get");
    page.run(3_100);
    page.wait("database/unavailable");
}

#[test]
fn a_push_has_its_key_before_the_server_answers() {
    let mut page = Page::open("wire-push");
    page.press("push");
    let mut server = page.connected();
    let path = server.heard()[0]["b"]["p"].as_str().unwrap().to_owned();
    assert_eq!(path.len(), "/todo/".len() + 20);
    server.answer(1, "ok", json!(""));
    page.wait("pushed 20 true");
}

#[test]
fn a_token_goes_over_the_socket_and_never_in_its_url() {
    let mut page = Page::open("wire-token");
    page.press("sign-in");
    page.press("legacy");
    let mut server = page.connected();
    assert!(!server.0.request.url.contains("token"));
    let heard = server.heard();
    assert_eq!(
        heard[0],
        json!({ "r": 1, "a": "auth", "b": { "cred": "token-1" } })
    );
    assert_eq!(heard[1]["a"], "p");
    server.answer(1, "ok", json!({}));
    server.answer(2, "ok", json!(""));
    page.wait("ok");
}

#[test]
fn a_child_listener_can_end_after_one_event() {
    let mut page = Page::open("wire-once");
    page.press("once");
    let server = page.connected();
    server.data("todo", json!({ "a": 1, "b": 2 }));
    server.answer(1, "ok", json!({}));
    page.wait("a");
    server.data("todo/c", json!(3));
    page.run(10);
    page.wait("a");
}

#[test]
fn a_kept_place_is_listened_to_until_it_is_let_go() {
    let mut page = Page::open("wire-sync");
    page.press("sync");
    page.press("off");
    let mut server = page.connected();
    let heard = server.heard();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0]["a"], "q");
}

#[test]
fn the_server_time_follows_the_handshake() {
    let mut page = Page::open("wire-time");
    page.press("time");
    let server = page.server();
    server.say(
        json!({ "t": "c", "d": { "t": "h", "d": { "ts": 1_767_300_000_000_i64, "h": "x" } } }),
    );
    page.run(1);
    page.press("time");
    page.app.wait_for("text:/17673000/").unwrap();
}

#[test]
fn a_list_follows_the_order_of_its_query() {
    let mut page = Page::open("wire-list");
    page.press("list");
    let server = page.connected();
    server.data("todo", json!({ "a": { "n": 1 }, "b": { "n": 2 } }));
    server.answer(1, "ok", json!({}));
    page.wait("+0 a | +1 b");
    server.data("todo/a/n", json!(3));
    page.wait("+0 a | +1 b | 0>1");
    server.data("todo/b", JsonValue::Null);
    page.wait("+0 a | +1 b | 0>1 | -0 b");
}

#[test]
fn a_sorted_list_follows_its_comparator() {
    let mut page = Page::open("wire-sorted");
    page.press("sorted");
    let server = page.connected();
    server.data("todo", json!({ "a": 1, "b": 2 }));
    server.answer(1, "ok", json!({}));
    page.wait("+0 a | +0 b");
}

#[test]
fn a_deleted_app_ends_its_listeners() {
    let mut page = Page::open("wire-delete");
    page.press("listen");
    let _server = page.connected();
    page.press("delete");
    page.wait("core/app-deleted");
    page.run(5_000);
    assert!(page.opened().is_none());
}

#[test]
fn references_and_queries_are_checked_where_they_are_made() {
    let app = initialize_app(FirebaseOptions::demo(), "wire-refs").unwrap();
    let db = Database::with_sockets(&app, None, sockets("wire-refs"));
    let place = ref_from_url(&db, "http://127.0.0.1:19000/a%20b/c?x=1").unwrap();
    assert_eq!(place.path(), "a b/c");
    assert_eq!(place.to_string(), "http://127.0.0.1:19000/a%20b/c");
    assert_eq!(place.parent().unwrap().key().as_deref(), Some("a b"));
    assert!(place.root().key().is_none());
    assert!(ref_from_url(&db, "https://other.test/a").is_err());
    assert!(query(&place, [order_by_child("n"), order_by_child("m")]).is_err());
    assert!(query(&place, [limit_to_last(0)]).is_err());
    assert!(query(&place, [start_at(1, None), start_at(2, None)]).is_ok());
    let ranged = [order_by_child("n"), start_at(1, None), end_at(2, Some("k"))];
    assert!(query(&place, ranged).is_ok());
    let error = futures_now(get(&place));
    assert_eq!(error.unwrap_err().code, "core/unavailable");
}

fn futures_now<T>(work: impl Future<Output = T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(work).poll(&mut cx) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the call waited"),
    }
}
