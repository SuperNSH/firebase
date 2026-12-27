use std::future::{Future, IntoFuture};
use std::ops::Deref;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nsh_core::time::unix_ms;
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, LogLevel, Subscription, error::UNAVAILABLE, lock, set_log_level,
    stream::PlatformTransport,
};
use serde_json::{Value as JsonValue, json};
use tokio::sync::oneshot;

use crate::database::{Database, DatabaseReference};
use crate::endpoint::decode_component;
use crate::engine::{DisconnectAction, EngineListener, EventType, Update};
use crate::link::{Registration, offline};
use crate::long_poll;
use crate::node::{Node, PRIORITY, Path};
use crate::push::push_id;
use crate::query::QueryParams;
use crate::snapshot::DataSnapshot;
use crate::validate::{
    invalid_argument, readable, valid_priority, valid_update, valid_value, writable,
};

pub type Query = DatabaseReference;

const MIN_CACHE_BYTES: usize = 1_048_576;
const MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;

static DATABASES: Mutex<Vec<KnownDatabase>> = Mutex::new(Vec::new());

struct KnownDatabase {
    app: Arc<FirebaseApp>,
    url: Option<String>,
    database: Arc<Database>,
}

pub fn get_database(app: &Arc<FirebaseApp>, url: Option<&str>) -> Arc<Database> {
    let mut known = lock(&DATABASES);
    known.retain(|entry| !entry.app.is_deleted());
    let found = known
        .iter()
        .find(|entry| Arc::ptr_eq(&entry.app, app) && entry.url.as_deref() == url);
    if let Some(found) = found {
        return Arc::clone(&found.database);
    }
    let database = Database::with_sockets(app, url, Arc::new(PlatformTransport));
    known.push(KnownDatabase {
        app: Arc::clone(app),
        url: url.map(str::to_owned),
        database: Arc::clone(&database),
    });
    database
}

#[derive(Debug, Clone, PartialEq)]
pub enum MockUserToken {
    Token(String),
    Claims(JsonValue),
}

pub fn connect_database_emulator(
    db: &Database,
    host: &str,
    port: u16,
    mock_user_token: Option<MockUserToken>,
) -> Result<(), FirebaseError> {
    let token = match mock_user_token {
        None => None,
        Some(MockUserToken::Token(token)) => Some(token),
        Some(MockUserToken::Claims(claims)) => {
            Some(mock_token(&claims, &db.app().options.project_id)?)
        }
    };
    db.use_emulator(host, port, token)
}

fn mock_token(user: &JsonValue, project_id: &str) -> Result<String, FirebaseError> {
    let sub = user["sub"]
        .as_str()
        .or(user["user_id"].as_str())
        .ok_or_else(|| invalid_argument("a mock user token needs sub or user_id"))?;
    let iat = user["iat"].as_i64().unwrap_or(0);
    let mut claims = json!({
        "iss": format!("https://securetoken.google.com/{project_id}"),
        "aud": project_id,
        "iat": iat,
        "exp": iat + 3600,
        "auth_time": iat,
        "sub": sub,
        "user_id": sub,
        "firebase": { "sign_in_provider": "custom", "identities": {} },
    });
    for (name, value) in user.as_object().into_iter().flatten() {
        claims[name.as_str()] = value.clone();
    }
    let encode = |part: &JsonValue| URL_SAFE_NO_PAD.encode(part.to_string());
    let header = json!({ "alg": "none", "type": "JWT" });
    Ok(format!("{}.{}.", encode(&header), encode(&claims)))
}

pub fn r#ref(db: &Arc<Database>, path: &str) -> DatabaseReference {
    db.r#ref(path)
}

pub fn ref_from_url(db: &Arc<Database>, url: &str) -> Result<DatabaseReference, FirebaseError> {
    let address = url.split('?').next().unwrap_or_default();
    let path = address
        .strip_prefix(&db.base_url())
        .filter(|path| path.is_empty() || path.starts_with('/'))
        .and_then(decode_component)
        .ok_or_else(|| invalid_argument("refFromURL takes a URL of this database"))?;
    Ok(db.r#ref(&path))
}

pub fn child(parent: &DatabaseReference, path: &str) -> DatabaseReference {
    parent.child(path)
}

pub async fn get(query: &Query) -> Result<DataSnapshot, FirebaseError> {
    query.query.validate()?;
    let path = readable(query.segments())?;
    let node = query.db.link()?.get(&path, &query.query).await?;
    Ok(DataSnapshot::new(query.r#ref(), node, query.query.clone()))
}

pub async fn set(
    reference: &DatabaseReference,
    value: impl Into<JsonValue>,
) -> Result<(), FirebaseError> {
    set_with_priority(reference, value, JsonValue::Null).await
}

pub async fn set_with_priority(
    reference: &DatabaseReference,
    value: impl Into<JsonValue>,
    priority: impl Into<JsonValue>,
) -> Result<(), FirebaseError> {
    let (value, priority) = (value.into(), priority.into());
    let path = writable(reference.segments())?;
    valid_value(&value)?;
    valid_priority(&priority)?;
    let link = reference.db.link()?;
    link.operation(|engine, done| engine.set(&path, &value, &priority, done))
        .await
}

pub async fn set_priority(
    reference: &DatabaseReference,
    priority: impl Into<JsonValue>,
) -> Result<(), FirebaseError> {
    let priority = priority.into();
    let mut path = writable(reference.segments())?;
    valid_priority(&priority)?;
    path.push(PRIORITY.to_owned());
    let link = reference.db.link()?;
    link.operation(|engine, done| engine.set(&path, &priority, &JsonValue::Null, done))
        .await
}

pub async fn update(
    reference: &DatabaseReference,
    values: impl Into<JsonValue>,
) -> Result<(), FirebaseError> {
    let values = values.into();
    let path = writable(reference.segments())?;
    valid_update(&values)?;
    let link = reference.db.link()?;
    link.operation(|engine, done| engine.update(&path, &values, done))
        .await
}

pub async fn remove(reference: &DatabaseReference) -> Result<(), FirebaseError> {
    set(reference, JsonValue::Null).await
}

pub struct ThenableReference {
    reference: DatabaseReference,
    written: oneshot::Receiver<Result<(), FirebaseError>>,
}

impl Deref for ThenableReference {
    type Target = DatabaseReference;

    fn deref(&self) -> &DatabaseReference {
        &self.reference
    }
}

impl IntoFuture for ThenableReference {
    type Output = Result<DatabaseReference, FirebaseError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output>>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            self.written.await.unwrap_or_else(|_| Err(offline()))?;
            Ok(self.reference)
        })
    }
}

pub fn push(
    parent: &DatabaseReference,
    value: Option<JsonValue>,
) -> Result<ThenableReference, FirebaseError> {
    let link = parent.db.link()?;
    let key = push_id(unix_ms() as i64 + link.server_time_offset());
    let reference = parent.child(&key);
    let (answer, written) = oneshot::channel();
    match value {
        None => {
            let _ = answer.send(Ok(()));
        }
        Some(value) => {
            let path = writable(reference.segments())?;
            valid_value(&value)?;
            let done = Box::new(move |result| {
                let _ = answer.send(result);
            });
            link.act(|engine| engine.set(&path, &value, &JsonValue::Null, done));
        }
    }
    Ok(ThenableReference { reference, written })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryConstraintType {
    EndAt,
    EndBefore,
    EqualTo,
    LimitToFirst,
    LimitToLast,
    OrderByChild,
    OrderByKey,
    OrderByPriority,
    OrderByValue,
    StartAfter,
    StartAt,
}

pub struct QueryConstraint {
    pub kind: QueryConstraintType,
    apply: Box<dyn Fn(&mut QueryParams)>,
}

fn constraint(
    kind: QueryConstraintType,
    apply: impl Fn(&mut QueryParams) + 'static,
) -> QueryConstraint {
    QueryConstraint {
        kind,
        apply: Box::new(apply),
    }
}

pub fn query(
    source: &Query,
    constraints: impl IntoIterator<Item = QueryConstraint>,
) -> Result<Query, FirebaseError> {
    let mut current = source.clone();
    for QueryConstraint { kind, apply } in constraints {
        let orders = matches!(
            kind,
            QueryConstraintType::OrderByChild
                | QueryConstraintType::OrderByKey
                | QueryConstraintType::OrderByPriority
                | QueryConstraintType::OrderByValue
        );
        if orders && current.query.order_by.is_some() {
            return Err(invalid_argument("a query has one orderBy"));
        }
        apply(&mut current.query);
        current.query.validate()?;
    }
    Ok(current)
}

pub fn end_at(value: impl Into<JsonValue>, key: Option<&str>) -> QueryConstraint {
    let (value, key) = (value.into(), key.map(str::to_owned));
    constraint(QueryConstraintType::EndAt, move |query| {
        query.end_at = Some(value.clone());
        query.end_key = key.clone();
    })
}

pub fn end_before(value: impl Into<JsonValue>, key: Option<&str>) -> QueryConstraint {
    let (value, key) = (value.into(), key.map(str::to_owned));
    constraint(QueryConstraintType::EndBefore, move |query| {
        query.end_before = Some(value.clone());
        query.end_key = key.clone();
    })
}

pub fn start_at(value: impl Into<JsonValue>, key: Option<&str>) -> QueryConstraint {
    let (value, key) = (value.into(), key.map(str::to_owned));
    constraint(QueryConstraintType::StartAt, move |query| {
        query.start_at = Some(value.clone());
        query.start_key = key.clone();
    })
}

pub fn start_after(value: impl Into<JsonValue>, key: Option<&str>) -> QueryConstraint {
    let (value, key) = (value.into(), key.map(str::to_owned));
    constraint(QueryConstraintType::StartAfter, move |query| {
        query.start_after = Some(value.clone());
        query.start_key = key.clone();
    })
}

pub fn equal_to(value: impl Into<JsonValue>, key: Option<&str>) -> QueryConstraint {
    let (value, key) = (value.into(), key.map(str::to_owned));
    constraint(QueryConstraintType::EqualTo, move |query| {
        query.equal_to = Some(value.clone());
        query.start_key = key.clone();
        query.end_key = key.clone();
    })
}

pub fn limit_to_first(limit: u32) -> QueryConstraint {
    constraint(QueryConstraintType::LimitToFirst, move |query| {
        query.limit_to_first = Some(limit);
    })
}

pub fn limit_to_last(limit: u32) -> QueryConstraint {
    constraint(QueryConstraintType::LimitToLast, move |query| {
        query.limit_to_last = Some(limit);
    })
}

fn ordering(kind: QueryConstraintType, order_by: &str) -> QueryConstraint {
    let order_by = order_by.to_owned();
    constraint(kind, move |query| query.order_by = Some(order_by.clone()))
}

pub fn order_by_child(path: &str) -> QueryConstraint {
    ordering(QueryConstraintType::OrderByChild, path)
}

pub fn order_by_key() -> QueryConstraint {
    ordering(QueryConstraintType::OrderByKey, crate::query::ORDER_KEY)
}

pub fn order_by_priority() -> QueryConstraint {
    ordering(
        QueryConstraintType::OrderByPriority,
        crate::query::ORDER_PRIORITY,
    )
}

pub fn order_by_value() -> QueryConstraint {
    ordering(QueryConstraintType::OrderByValue, crate::query::ORDER_VALUE)
}

#[derive(Default)]
pub struct ListenerOptions {
    only_once: bool,
    cancel: Option<Box<dyn Fn(FirebaseError)>>,
}

impl ListenerOptions {
    pub fn only_once(mut self) -> Self {
        self.only_once = true;
        self
    }

    pub fn on_cancel(mut self, cancel: impl Fn(FirebaseError) + 'static) -> Self {
        self.cancel = Some(Box::new(cancel));
        self
    }
}

fn listen(
    kind: EventType,
    query: &Query,
    callback: impl Fn(DataSnapshot, Option<String>) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    let params = query.query.clone();
    params.validate()?;
    let path = readable(query.segments())?;
    let link = query.db.link()?;
    let id = link.next_registration();
    let (ended, cancelled) = (Rc::downgrade(&link), Rc::downgrade(&link));
    let ListenerOptions { only_once, cancel } = options;
    let (source, sorted) = (query.r#ref(), params.clone());
    let listener = EngineListener::new(
        kind,
        move |event| {
            if only_once && let Some(link) = ended.upgrade() {
                link.unregister(id);
            }
            let node = event.node.clone();
            let snapshot = match &event.key {
                Some(key) => DataSnapshot::new(source.child(key), node, QueryParams::default()),
                None => DataSnapshot::new(source.clone(), node, sorted.clone()),
            };
            callback(snapshot, event.previous.clone());
        },
        move |error| {
            if let Some(link) = cancelled.upgrade() {
                link.unregister(id);
            }
            if let Some(cancel) = &cancel {
                cancel(error);
            }
        },
    );
    let registration = Registration {
        path,
        query: params,
        listener,
        kept: false,
    };
    Ok(link.register(id, registration))
}

pub fn on_value(
    query: &Query,
    callback: impl Fn(DataSnapshot) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    listen(
        EventType::Value,
        query,
        move |snapshot, _| callback(snapshot),
        options,
    )
}

pub fn on_child_added(
    query: &Query,
    callback: impl Fn(DataSnapshot, Option<String>) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    listen(EventType::ChildAdded, query, callback, options)
}

pub fn on_child_changed(
    query: &Query,
    callback: impl Fn(DataSnapshot, Option<String>) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    listen(EventType::ChildChanged, query, callback, options)
}

pub fn on_child_moved(
    query: &Query,
    callback: impl Fn(DataSnapshot, Option<String>) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    listen(EventType::ChildMoved, query, callback, options)
}

pub fn on_child_removed(
    query: &Query,
    callback: impl Fn(DataSnapshot) + 'static,
    options: ListenerOptions,
) -> Result<Subscription, FirebaseError> {
    listen(
        EventType::ChildRemoved,
        query,
        move |snapshot, _| callback(snapshot),
        options,
    )
}

pub fn off(query: &Query, event_type: Option<EventType>) -> Result<(), FirebaseError> {
    let link = query.db.link()?;
    link.off(&query.segments(), &query.query, event_type);
    Ok(())
}

pub struct OnDisconnect {
    reference: DatabaseReference,
}

impl OnDisconnect {
    pub async fn set(&self, value: impl Into<JsonValue>) -> Result<(), FirebaseError> {
        self.set_with_priority(value, JsonValue::Null).await
    }

    pub async fn set_with_priority(
        &self,
        value: impl Into<JsonValue>,
        priority: impl Into<JsonValue>,
    ) -> Result<(), FirebaseError> {
        let (value, priority) = (value.into(), priority.into());
        valid_value(&value)?;
        valid_priority(&priority)?;
        self.ask(DisconnectAction::Set, &value, &priority).await
    }

    pub async fn update(&self, values: impl Into<JsonValue>) -> Result<(), FirebaseError> {
        let values = values.into();
        valid_update(&values)?;
        self.ask(DisconnectAction::Merge, &values, &JsonValue::Null)
            .await
    }

    pub async fn remove(&self) -> Result<(), FirebaseError> {
        self.set(JsonValue::Null).await
    }

    pub async fn cancel(&self) -> Result<(), FirebaseError> {
        self.ask(DisconnectAction::Cancel, &JsonValue::Null, &JsonValue::Null)
            .await
    }

    async fn ask(
        &self,
        action: DisconnectAction,
        value: &JsonValue,
        priority: &JsonValue,
    ) -> Result<(), FirebaseError> {
        let path = writable(self.reference.segments())?;
        let link = self.reference.db.link()?;
        link.operation(|engine, done| engine.on_disconnect(action, &path, value, priority, done))
            .await
    }
}

pub fn on_disconnect(reference: &DatabaseReference) -> OnDisconnect {
    OnDisconnect {
        reference: reference.r#ref(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransactionOptions {
    pub apply_locally: bool,
}

impl Default for TransactionOptions {
    fn default() -> Self {
        Self {
            apply_locally: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransactionOutcome {
    pub committed: bool,
    pub snapshot: DataSnapshot,
}

pub async fn run_transaction(
    reference: &DatabaseReference,
    transaction_update: impl Fn(Option<&JsonValue>) -> Option<JsonValue> + 'static,
    options: TransactionOptions,
) -> Result<TransactionOutcome, FirebaseError> {
    let path = writable(reference.segments())?;
    let link = reference.db.link()?;
    let apply: Update = Rc::new(move |current| {
        let current = (!current.is_null()).then_some(current);
        let Some(next) = transaction_update(current) else {
            return Ok(None);
        };
        valid_value(&next)?;
        Ok(Some(next))
    });
    let (answer, answered) = oneshot::channel::<Result<(bool, Node), FirebaseError>>();
    let done = Box::new(move |result| {
        let _ = answer.send(result);
    });
    link.act(|engine| engine.transaction(&path, apply, options.apply_locally, done));
    let (committed, node) = answered.await.unwrap_or_else(|_| Err(offline()))?;
    Ok(TransactionOutcome {
        committed,
        snapshot: DataSnapshot::new(reference.r#ref(), node, QueryParams::default()),
    })
}

pub fn keep_synced(query: &Query, keep: bool) -> Result<(), FirebaseError> {
    let params = query.query.clone();
    params.validate()?;
    let path: Path = readable(query.segments())?;
    let link = query.db.link()?;
    match (keep, link.kept(&path, &params)) {
        (true, None) => {
            let id = link.next_registration();
            let refused = Rc::downgrade(&link);
            let listener = EngineListener::new(
                EventType::Value,
                |_| {},
                move |_| {
                    if let Some(link) = refused.upgrade() {
                        link.unregister(id);
                    }
                },
            );
            let registration = Registration {
                path,
                query: params,
                listener,
                kept: true,
            };
            link.add(id, registration);
        }
        (false, Some(id)) => link.unregister(id),
        _ => {}
    }
    Ok(())
}

pub fn go_offline(db: &Database) -> Result<(), FirebaseError> {
    db.link()?.go_offline();
    Ok(())
}

pub fn go_online(db: &Database) -> Result<(), FirebaseError> {
    db.link()?.go_online();
    Ok(())
}

pub fn purge_outstanding_writes(db: &Database) -> Result<(), FirebaseError> {
    db.link()?
        .act(|engine| engine.cancel_writes("write_cancelled"));
    Ok(())
}

pub fn get_server_time(db: &Database) -> Result<f64, FirebaseError> {
    let link = db.link()?;
    link.act(|engine| engine.connect());
    Ok(unix_ms() + link.server_time_offset() as f64)
}

pub fn server_timestamp() -> JsonValue {
    json!({ ".sv": "timestamp" })
}

pub fn increment(delta: f64) -> Result<JsonValue, FirebaseError> {
    if !delta.is_finite() {
        return Err(invalid_argument("increment takes a finite number"));
    }
    Ok(json!({ ".sv": { "increment": crate::node::number(delta) } }))
}

pub async fn set_persistence_enabled(db: &Database, enabled: bool) -> Result<(), FirebaseError> {
    db.link()?.persist(enabled).await;
    Ok(())
}

pub fn set_persistence_cache_size_bytes(db: &Database, bytes: usize) -> Result<(), FirebaseError> {
    if !(MIN_CACHE_BYTES..=MAX_CACHE_BYTES).contains(&bytes) {
        return Err(invalid_argument(
            "the cache size is from 1 MB to 2 MB: NSH Storage holds 5 MiB for the whole app",
        ));
    }
    db.link()?.limit_saved(bytes);
    Ok(())
}

pub fn set_logging_enabled(_db: &Database, enabled: bool) {
    enable_logging(enabled);
}

pub fn enable_logging(enabled: bool) {
    set_log_level(if enabled {
        LogLevel::Debug
    } else {
        LogLevel::Warn
    });
}

pub fn force_web_sockets() {
    long_poll::force(false);
}

pub fn force_long_polling() -> Result<(), FirebaseError> {
    if cfg!(target_arch = "wasm32") {
        // why: the official SDK long polls in browsers with script tags, not fetch.
        return Err(FirebaseError::new(
            UNAVAILABLE,
            "long polling needs a native app",
        ));
    }
    long_poll::force(true);
    Ok(())
}
