use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nsh_core::{JsonValue, platform::HttpRequest, prelude::*};
use nsh_engine::{EngineConfig, Root, net::network};
use nsh_firebase_core::{
    FirebaseError, FirebaseOptions, initialize_app, lock,
    stream::{Connection, PlatformTransport, StreamEvent, StreamRequest, StreamTransport},
};
use nsh_firebase_database::{
    DataSnapshot, Database, DatabaseReference, ListenerOptions, MockUserToken, TransactionOptions,
    connect_database_emulator, force_long_polling, force_web_sockets, get, go_offline, go_online,
    on_child_added, on_child_changed, on_child_moved, on_child_removed, on_disconnect, on_value,
    order_by_child, query, remove, run_transaction, set, update,
};
use nsh_testing::Headless;
use serde_json::json;

const HOST: &str = "http://127.0.0.1:19000";

type Outcome = Result<String, FirebaseError>;
type Scenario = fn() -> Pin<Box<dyn Future<Output = Outcome>>>;
type Seen = Rc<RefCell<Vec<String>>>;

static PLAYING: Mutex<()> = Mutex::new(());
static SCENARIO: Mutex<Option<Scenario>> = Mutex::new(None);

#[derive(Default)]
struct Droppable {
    cuts: Arc<AtomicU64>,
}

impl StreamTransport for Droppable {
    fn http(&self, request: StreamRequest) -> Connection {
        PlatformTransport.http(request)
    }

    fn socket(&self, request: StreamRequest) -> Connection {
        let (outer, mut driver) = Connection::pair();
        let mut inner = PlatformTransport.socket(request);
        let cuts = Arc::clone(&self.cuts);
        let known = cuts.load(Ordering::SeqCst);
        Owner::detached().run(|| {
            spawn(async move {
                while cuts.load(Ordering::SeqCst) == known && !driver.is_dropped() {
                    tokio::select! {
                        event = inner.next() => match event {
                            Some(event) => drop(driver.emit(event)),
                            None => return,
                        },
                        message = driver.next_message() => match message {
                            Some(message) => drop(inner.send(message)),
                            None => return,
                        },
                        () = timer(Duration::from_millis(20)) => {}
                    }
                }
                driver.emit(StreamEvent::Closed {
                    code: 1006,
                    reason: String::new(),
                });
            });
        });
        outer
    }
}

struct Client {
    db: Arc<Database>,
    cuts: Arc<AtomicU64>,
}

impl Client {
    fn new(url: Option<&str>) -> Self {
        let app = initialize_app(FirebaseOptions::demo(), "sandbox-live").unwrap();
        let transport = Droppable::default();
        let cuts = Arc::clone(&transport.cuts);
        let db = Database::with_sockets(&app, url, Arc::new(transport));
        Self { db, cuts }
    }

    fn at(&self, place: &str) -> DatabaseReference {
        self.db.r#ref(&format!("sandbox-live-rust/{place}"))
    }

    async fn fresh(&self, place: &str) -> Result<(), FirebaseError> {
        remove(&self.at(place)).await
    }

    fn drop_socket(&self) {
        self.cuts.fetch_add(1, Ordering::SeqCst);
    }
}

async fn heard(seen: &Seen, expected: &str) -> Result<(), FirebaseError> {
    for _ in 0..500 {
        if seen.borrow().iter().any(|known| known == expected) {
            return Ok(());
        }
        timer(Duration::from_millis(10)).await;
    }
    let what = format!("{expected} never came: {}", seen.borrow().join(" "));
    Err(FirebaseError::new("test/silent", what))
}

fn values(place: &DatabaseReference) -> Result<Seen, FirebaseError> {
    let seen = Seen::default();
    let (shown, refused) = (Rc::clone(&seen), Rc::clone(&seen));
    let options =
        ListenerOptions::default().on_cancel(move |error| refused.borrow_mut().push(error.code));
    let record = move |snapshot: DataSnapshot| shown.borrow_mut().push(snapshot.val().to_string());
    std::mem::forget(on_value(place, record, options)?);
    Ok(seen)
}

fn named(previous: Option<String>) -> String {
    previous.unwrap_or_else(|| "null".to_owned())
}

async fn children() -> Outcome {
    let (a, b) = (Client::new(None), Client::new(None));
    a.fresh("children").await?;
    let list = query(&b.at("children"), [order_by_child("n")])?;
    let seen = Seen::default();
    let (added, changed, moved, removed) = (
        Rc::clone(&seen),
        Rc::clone(&seen),
        Rc::clone(&seen),
        Rc::clone(&seen),
    );
    let key = |child: &DataSnapshot| child.key().unwrap_or_default();
    let options = ListenerOptions::default;
    let _subscriptions = [
        on_child_added(
            &list,
            move |child, previous| {
                added
                    .borrow_mut()
                    .push(format!("+{}<{}", key(&child), named(previous)));
            },
            options(),
        )?,
        on_child_changed(
            &list,
            move |child, _| {
                changed.borrow_mut().push(format!("~{}", key(&child)));
            },
            options(),
        )?,
        on_child_moved(
            &list,
            move |child, previous| {
                moved
                    .borrow_mut()
                    .push(format!(">{}<{}", key(&child), named(previous)));
            },
            options(),
        )?,
        on_child_removed(
            &list,
            move |child| {
                removed.borrow_mut().push(format!("-{}", key(&child)));
            },
            options(),
        )?,
    ];
    let place = a.at("children");
    set(&place, json!({ "x": { "n": 1 }, "y": { "n": 2 } })).await?;
    heard(&seen, "+y<x").await?;
    update(&place, json!({ "x/n": 3 })).await?;
    heard(&seen, "~x").await?;
    remove(&place.child("y")).await?;
    heard(&seen, "-y").await?;
    Ok(seen.borrow().join(" "))
}

async fn presence() -> Outcome {
    let (a, b) = (Client::new(None), Client::new(None));
    a.fresh("presence").await?;
    let seen = values(&b.at("presence"))?;
    let place = a.at("presence");
    set(&place, "here").await?;
    on_disconnect(&place).set("gone").await?;
    heard(&seen, "\"here\"").await?;
    a.drop_socket();
    heard(&seen, "\"gone\"").await?;
    set(&place, "back").await?;
    heard(&seen, "\"back\"").await?;
    Ok("here gone back".to_owned())
}

async fn offline() -> Outcome {
    let (a, b) = (Client::new(None), Client::new(None));
    a.fresh("offline").await?;
    let seen = values(&b.at("offline"))?;
    heard(&seen, "null").await?;
    go_offline(&a.db)?;
    let place = a.at("offline");
    let written = Rc::new(Cell::new(false));
    let landed = Rc::clone(&written);
    spawn(async move { landed.set(set(&place, "from offline").await.is_ok()) });
    timer(Duration::from_millis(300)).await;
    let before = seen.borrow().join(" ");
    go_online(&a.db)?;
    heard(&seen, "\"from offline\"").await?;
    timer(Duration::from_millis(300)).await;
    Ok(format!("{before} {}", written.get()))
}

fn mock_token(user: &str, iat: u64) -> String {
    let encode = |part: JsonValue| URL_SAFE_NO_PAD.encode(part.to_string());
    let claims = json!({
        "iss": "https://securetoken.google.com/demo-nsh", "aud": "demo-nsh",
        "sub": user, "user_id": user, "iat": iat, "auth_time": iat, "exp": 4_000_000_000_u64,
    });
    format!(
        "{}.{}.",
        encode(json!({ "alg": "none", "type": "JWT" })),
        encode(claims)
    )
}

async fn refresh() -> Outcome {
    let rules = json!({ "rules": { ".read": "auth != null", ".write": "auth.uid === 'ada'" } });
    let request = HttpRequest::new(
        "PUT",
        format!("{HOST}/.settings/rules.json?ns=sandbox-rust"),
    )
    .header("authorization", "Bearer owner")
    .body(rules.to_string());
    let status = fetch(request).await.map(|response| response.status());
    if status != Ok(200) {
        return Ok(format!("rules {status:?}"));
    }
    let url = format!("{HOST}?ns=sandbox-rust");
    let open = || Client::new(Some(&url));
    let (a, b, stranger) = (open(), open(), open());
    a.db.set_auth_token(Some(mock_token("bob", 1)));
    let ada = MockUserToken::Claims(json!({ "sub": "ada" }));
    connect_database_emulator(&b.db, "127.0.0.1", 19_000, Some(ada))?;
    let denied = get(&stranger.at("token"))
        .await
        .err()
        .map(|error| error.code);
    let seen = values(&a.at("token"))?;
    set(&b.at("token"), "before").await?;
    heard(&seen, "\"before\"").await?;
    a.db.set_auth_token(Some(mock_token("bob", 2)));
    set(&b.at("token"), "after").await?;
    heard(&seen, "\"after\"").await?;
    let refused = set(&a.at("token"), "bob")
        .await
        .err()
        .map(|error| error.code);
    a.db.set_auth_token(None);
    heard(&seen, "database/permission-denied").await?;
    Ok([denied, refused]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" "))
}

async fn transactions() -> Outcome {
    let (a, b) = (Client::new(None), Client::new(None));
    a.fresh("transactions").await?;
    let count = |current: Option<&JsonValue>| {
        Some(json!(current.and_then(JsonValue::as_i64).unwrap_or(0) + 1))
    };
    let options = TransactionOptions::default();
    let (first, second) = (a.at("transactions"), b.at("transactions"));
    let (one, two, three, four) = tokio::join!(
        run_transaction(&first, count, options),
        run_transaction(&second, count, options),
        run_transaction(&first, count, options),
        run_transaction(&second, count, options),
    );
    let mut committed = 0;
    for done in [one, two, three, four] {
        committed += u32::from(done?.committed);
    }
    Ok(format!("{committed} {}", get(&first).await?.val()))
}

async fn large() -> Outcome {
    let (a, b) = (Client::new(None), Client::new(None));
    let value = json!("\u{e9}\u{1f600}".repeat(20_000));
    set(&a.at("large"), value.clone()).await?;
    Ok((get(&b.at("large")).await?.val() == value).to_string())
}

#[component]
fn ScenarioApp() -> impl IntoElement {
    let line = signal("running".to_owned());
    let scenario = lock(&SCENARIO).unwrap();
    spawn(async move {
        line.set(match scenario().await {
            Ok(answer) => format!("done: {answer}"),
            Err(error) => format!("failed: {error}"),
        });
    });
    view().child(text(move || line.get()))
}

fn plays(scenario: Scenario, answer: &str) {
    let _playing = lock(&PLAYING);
    *lock(&SCENARIO) = Some(scenario);
    let mut config = EngineConfig::new(Root::of::<ScenarioApp>());
    config.network = Some(network());
    let mut app = Headless::start(config).unwrap();
    let line = format!("text:done: {answer}");
    app.wait_for_within(&line, Duration::from_secs(20)).unwrap();
}

async fn polling() -> Outcome {
    force_long_polling()?;
    let a = Client::new(None);
    a.fresh("polling").await?;
    let seen = values(&a.at("polling"))?;
    let long = "é".repeat(3_000);
    set(&a.at("polling"), long.clone()).await?;
    heard(&seen, &format!("\"{long}\"")).await?;
    let read = get(&a.at("polling")).await?.val();
    go_offline(&a.db)?;
    force_web_sockets();
    Ok((read == json!(long)).to_string())
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn long_polling_reads_and_writes_against_the_emulator() {
    plays(|| Box::pin(polling()), "true");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_second_client_hears_each_child_event() {
    plays(|| Box::pin(children()), "+x<null +y<x >x<y ~x -y");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn what_was_asked_for_a_disconnect_happens_when_the_socket_drops() {
    plays(|| Box::pin(presence()), "here gone back");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_write_made_offline_lands_after_the_connection_returns() {
    plays(|| Box::pin(offline()), "null true");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_listener_outlives_a_refreshed_token_and_ends_with_a_revoked_one() {
    let denied = "database/permission-denied database/permission-denied";
    plays(|| Box::pin(refresh()), denied);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn transactions_of_two_clients_add_up() {
    plays(|| Box::pin(transactions()), "4 4");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_value_longer_than_a_frame_arrives_whole() {
    plays(|| Box::pin(large()), "true");
}
