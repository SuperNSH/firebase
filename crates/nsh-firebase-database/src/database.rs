use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nsh_core::element::HttpResponse;
use nsh_core::platform::HttpRequest;
use nsh_core::prelude::{cleanup, signal, try_os};
use nsh_core::time::unix_ms;
use nsh_firebase_core::{
    AppCheckTokenRequest, EmulatedService, EmulatorEndpoint, FirebaseApp, FirebaseError,
    FirebaseService,
    error::{ACCESS_DENIED, APP_DELETED, INVALID_ARGUMENT, NETWORK, UNAVAILABLE},
    get_app, lock,
    stream::{PlatformTransport, StreamTransport as SocketTransport},
    transport::send,
};
use serde_json::Value as JsonValue;

use crate::endpoint::Endpoint;
use crate::engine::status_error;
use crate::link::Link;
use crate::listener::{
    EngineReconnect, ListenHandle, ListenSignals, Listener, ReconnectClock, StreamTransport,
};
use crate::live::start_subscriber;
use crate::node::{Node, Path, join_path, parse_path};
use crate::push::push_id;
use crate::query::{QueryParams, encode_component, sort_children};
use crate::stream::HttpStreams;

#[derive(Debug, Clone, PartialEq)]
pub struct TransactionResult {
    pub committed: bool,
    pub snapshot: Option<JsonValue>,
}

const MAX_TRANSACTION_ATTEMPTS: u32 = 25;
const STALE: &str = "database/data-stale";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static LINKS: RefCell<HashMap<u64, Rc<Link>>> = RefCell::default();
}

pub struct Database {
    id: u64,
    app: Arc<FirebaseApp>,
    endpoint: Mutex<Endpoint>,
    auth_token: Arc<Mutex<Option<String>>>,
    transport: Arc<dyn StreamTransport>,
    sockets: Arc<dyn SocketTransport>,
}

impl Database {
    pub fn from_app(
        app: &FirebaseApp,
        transport: Arc<dyn StreamTransport>,
    ) -> Result<Arc<Self>, FirebaseError> {
        let app = get_app(&app.name)?;
        Ok(Self::build(
            app,
            None,
            transport,
            Arc::new(PlatformTransport),
        ))
    }

    pub fn with_sockets(
        app: &Arc<FirebaseApp>,
        url: Option<&str>,
        sockets: Arc<dyn SocketTransport>,
    ) -> Arc<Self> {
        Self::build(Arc::clone(app), url, Arc::new(HttpStreams), sockets)
    }

    fn build(
        app: Arc<FirebaseApp>,
        url: Option<&str>,
        transport: Arc<dyn StreamTransport>,
        sockets: Arc<dyn SocketTransport>,
    ) -> Arc<Self> {
        let base = url.map_or_else(|| service_url(&app), str::to_owned);
        let own = url
            .map(str::to_owned)
            .or_else(|| app.options.database_url.clone())
            .unwrap_or_else(|| {
                format!(
                    "https://{}-default-rtdb.firebaseio.com",
                    app.options.project_id
                )
            });
        let mut endpoint = Endpoint::parse(&base);
        if endpoint.namespace.is_none() {
            endpoint.namespace = Endpoint::parse(&own).namespace;
        }
        Arc::new(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            app,
            endpoint: Mutex::new(endpoint),
            auth_token: Arc::default(),
            transport,
            sockets,
        })
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.app
    }

    pub fn base_url(&self) -> String {
        lock(&self.endpoint).base.clone()
    }

    pub fn set_auth_token(&self, token: Option<String>) {
        *lock(&self.auth_token) = token;
        if let Some(link) = self.known_link() {
            link.manual_token_changed();
        }
    }

    pub(crate) fn use_emulator(
        &self,
        host: &str,
        port: u16,
        token: Option<String>,
    ) -> Result<(), FirebaseError> {
        if self.known_link().is_some() {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "connect the database emulator before using the database",
            ));
        }
        let emulator = EmulatorEndpoint {
            host: Some(host.to_owned()),
            port,
        };
        self.app
            .connect_emulator(EmulatedService::Database, emulator);
        let mut endpoint = lock(&self.endpoint);
        *endpoint = Endpoint {
            namespace: endpoint.namespace.take(),
            ..Endpoint::parse(&service_url(&self.app))
        };
        drop(endpoint);
        if token.is_some() {
            *lock(&self.auth_token) = token;
        }
        Ok(())
    }

    fn known_link(&self) -> Option<Rc<Link>> {
        LINKS.with_borrow(|links| links.get(&self.id).cloned())
    }

    pub(crate) fn link(&self) -> Result<Rc<Link>, FirebaseError> {
        if self.app.is_deleted() {
            return Err(FirebaseError::new(APP_DELETED, "the app was deleted"));
        }
        if try_os().is_none() {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "the database needs a running NSH app",
            ));
        }
        if let Some(link) = self.known_link() {
            return Ok(link);
        }
        let link = Link::new(
            Arc::clone(&self.app),
            lock(&self.endpoint).clone(),
            Arc::clone(&self.auth_token),
            Arc::clone(&self.sockets),
        );
        LINKS.with_borrow_mut(|links| links.insert(self.id, Rc::clone(&link)));
        Ok(link)
    }

    pub(crate) async fn signed_in(&self) -> Result<bool, FirebaseError> {
        if lock(&self.auth_token).is_some() {
            return Ok(true);
        }
        Ok(self.app.auth_token(false).await?.is_some())
    }

    pub fn r#ref(self: &Arc<Self>, path: &str) -> DatabaseReference {
        DatabaseReference::at(self, &parse_path(path))
    }
}

fn service_url(app: &FirebaseApp) -> String {
    app.service_url(FirebaseService::Database, "")
}

#[derive(Clone)]
pub struct DatabaseReference {
    pub(crate) db: Arc<Database>,
    path: String,
    pub(crate) query: QueryParams,
}

impl DatabaseReference {
    fn at(db: &Arc<Database>, path: &[String]) -> Self {
        Self {
            db: Arc::clone(db),
            path: path.join("/"),
            query: QueryParams::default(),
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn database(&self) -> &Arc<Database> {
        &self.db
    }

    pub fn query(&self) -> &QueryParams {
        &self.query
    }

    pub(crate) fn segments(&self) -> Path {
        parse_path(&self.path)
    }

    pub fn key(&self) -> Option<String> {
        self.segments().pop()
    }

    pub fn r#ref(&self) -> Self {
        Self::at(&self.db, &self.segments())
    }

    pub fn root(&self) -> Self {
        Self::at(&self.db, &[])
    }

    pub fn parent(&self) -> Option<Self> {
        let segments = self.segments();
        let (_, parent) = segments.split_last()?;
        Some(Self::at(&self.db, parent))
    }

    pub fn is_equal(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.db, &other.db) && self.path == other.path && self.query == other.query
    }

    #[must_use = "a reference does nothing until a call runs"]
    pub fn child(&self, path: &str) -> Self {
        let mut segments = self.segments();
        segments.extend(parse_path(path));
        Self::at(&self.db, &segments)
    }

    fn url(&self, params: &[(String, String)]) -> String {
        lock(&self.db.endpoint).rest_url(&self.segments(), params)
    }

    fn plain_url(&self) -> String {
        self.url(&[])
    }

    async fn request(&self, request: HttpRequest) -> Result<HttpResponse, FirebaseError> {
        let app_check = self
            .db
            .app
            .app_check_token(AppCheckTokenRequest::default())
            .await;
        match app_check {
            Ok(Some(token)) => send(request.header("X-Firebase-AppCheck", token)).await,
            _ => send(request).await,
        }
    }

    pub async fn get(&self) -> Result<Option<JsonValue>, FirebaseError> {
        let params = self.query.encode()?;
        if self.db.signed_in().await? {
            let link = self.db.link()?;
            let node = link.get(&self.segments(), &self.query).await?;
            return Ok(self.ordered(&node));
        }
        let response = self.request(HttpRequest::get(self.url(&params))).await?;
        let text = map_status(response)?.text();
        let mut value = parse_optional(&text)?;
        if let Some(value) = &mut value
            && !self.query.is_empty()
        {
            sort_children(value, &self.query.order());
        }
        Ok(value)
    }

    pub(crate) fn ordered(&self, node: &Node) -> Option<JsonValue> {
        match node.to_json(false) {
            JsonValue::Null => None,
            JsonValue::Object(_) if !self.query.is_empty() => Some(
                self.query
                    .sorted(node)
                    .into_iter()
                    .map(|(key, child)| (key, child.to_json(false)))
                    .collect(),
            ),
            value => Some(value),
        }
    }

    pub async fn set(&self, value: &JsonValue) -> Result<(), FirebaseError> {
        if self.db.signed_in().await? {
            let (path, link) = (self.segments(), self.db.link()?);
            return link
                .operation(|engine, done| engine.set(&path, value, &JsonValue::Null, done))
                .await;
        }
        let request = HttpRequest::new("PUT", self.plain_url()).body(value.to_string());
        map_status(self.request(request).await?)?;
        Ok(())
    }

    pub async fn update(&self, value: &JsonValue) -> Result<(), FirebaseError> {
        if !value.is_object() {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "update takes an object of relative paths to values",
            ));
        }
        if self.db.signed_in().await? {
            let (path, link) = (self.segments(), self.db.link()?);
            return link
                .operation(|engine, done| engine.update(&path, value, done))
                .await;
        }
        let request = HttpRequest::new("PATCH", self.plain_url()).body(value.to_string());
        map_status(self.request(request).await?)?;
        Ok(())
    }

    pub async fn remove(&self) -> Result<(), FirebaseError> {
        if self.db.signed_in().await? {
            return self.set(&JsonValue::Null).await;
        }
        let request = HttpRequest::new("DELETE", self.plain_url());
        map_status(self.request(request).await?)?;
        Ok(())
    }

    pub async fn push(&self, value: &JsonValue) -> Result<String, FirebaseError> {
        let id = push_id(unix_ms() as i64);
        self.child(&id).set(value).await?;
        Ok(id)
    }

    pub async fn transaction(
        &self,
        apply: impl Fn(Option<&JsonValue>) -> Option<JsonValue> + Send + Sync,
    ) -> Result<TransactionResult, FirebaseError> {
        if self.db.signed_in().await? {
            return self.live_transaction(apply).await;
        }
        let url = self.plain_url();
        for _ in 0..MAX_TRANSACTION_ATTEMPTS {
            let read = HttpRequest::get(url.clone()).header("X-Firebase-ETag", "true");
            let response = map_status(self.request(read).await?)?;
            let Some(etag) = response.header("ETag").map(str::to_owned) else {
                return Err(FirebaseError::new(
                    NETWORK,
                    "the database sent no ETag for the transaction read",
                ));
            };
            let current = parse_optional(&response.text())?;
            let Some(next) = apply(current.as_ref()) else {
                return Ok(TransactionResult {
                    committed: false,
                    snapshot: current,
                });
            };
            let write = HttpRequest::new("PUT", url.clone())
                .body(next.to_string())
                .header("if-match", etag);
            let response = self.request(write).await?;
            if response.status() == 412 {
                continue;
            }
            return Ok(TransactionResult {
                committed: true,
                snapshot: parse_optional(&map_status(response)?.text())?,
            });
        }
        Err(status_error("maxretry"))
    }

    async fn live_transaction(
        &self,
        apply: impl Fn(Option<&JsonValue>) -> Option<JsonValue>,
    ) -> Result<TransactionResult, FirebaseError> {
        let (path, link) = (self.segments(), self.db.link()?);
        for _ in 0..MAX_TRANSACTION_ATTEMPTS {
            let node = link.get(&path, &QueryParams::default()).await?;
            let current = self.r#ref().ordered(&node);
            let Some(next) = apply(current.as_ref()) else {
                return Ok(TransactionResult {
                    committed: false,
                    snapshot: current,
                });
            };
            let written = link
                .operation(|engine, done| engine.compare_and_set(&path, &node, &next, done))
                .await;
            match written {
                Ok(()) => {
                    return Ok(TransactionResult {
                        committed: true,
                        snapshot: self.r#ref().ordered(&Node::from_json(&next)),
                    });
                }
                Err(error) if error.code == STALE => {}
                Err(error) => return Err(error),
            }
        }
        Err(status_error("maxretry"))
    }

    #[must_use]
    pub fn order_by_child(&self, key: &str) -> Self {
        self.with_query(|query| query.order_by = Some(key.to_owned()))
    }

    #[must_use]
    pub fn order_by_key(&self) -> Self {
        self.order_by_child(crate::query::ORDER_KEY)
    }

    #[must_use]
    pub fn order_by_value(&self) -> Self {
        self.order_by_child(crate::query::ORDER_VALUE)
    }

    #[must_use]
    pub fn order_by_priority(&self) -> Self {
        self.order_by_child(crate::query::ORDER_PRIORITY)
    }

    #[must_use]
    pub fn start_at(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.start_at = Some(value.into()))
    }

    #[must_use]
    pub fn start_after(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.start_after = Some(value.into()))
    }

    #[must_use]
    pub fn end_at(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.end_at = Some(value.into()))
    }

    #[must_use]
    pub fn end_before(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.end_before = Some(value.into()))
    }

    #[must_use]
    pub fn equal_to(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.equal_to = Some(value.into()))
    }

    #[must_use]
    pub fn limit_to_first(&self, count: u32) -> Self {
        self.with_query(|query| query.limit_to_first = Some(count))
    }

    #[must_use]
    pub fn limit_to_last(&self, count: u32) -> Self {
        self.with_query(|query| query.limit_to_last = Some(count))
    }

    pub(crate) fn with_query(&self, change: impl FnOnce(&mut QueryParams)) -> Self {
        let mut reference = self.clone();
        change(&mut reference.query);
        reference
    }

    pub fn listen(
        &self,
        reconnect: Arc<dyn ReconnectClock>,
        listener: Listener,
    ) -> Result<ListenHandle, FirebaseError> {
        self.query.validate()?;
        Ok(start_subscriber(self.clone(), reconnect, listener))
    }

    pub fn on_value(&self) -> Result<ListenSignals, FirebaseError> {
        let value = signal::<Option<JsonValue>>(None);
        let status = signal(crate::listener::ListenStatus::Connecting);
        let (listener_value, listener_status) = (value, status);
        let listener: Listener = Arc::new(move |snapshot, state| {
            listener_value.try_set(snapshot.cloned());
            listener_status.try_set(state);
        });
        let handle = self.listen(Arc::new(EngineReconnect), listener)?;
        cleanup({
            let handle = handle.clone();
            move || handle.off()
        });
        Ok(ListenSignals {
            value,
            status,
            handle,
        })
    }

    pub(crate) fn stream_request(&self, params: &[(String, String)]) -> HttpRequest {
        HttpRequest::get(self.url(params)).header("Accept", "text/event-stream")
    }

    pub(crate) fn streams(&self) -> Arc<dyn StreamTransport> {
        Arc::clone(&self.db.transport)
    }
}

impl std::fmt::Display for DatabaseReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path: Path = self
            .segments()
            .iter()
            .map(|part| encode_component(part))
            .collect();
        write!(f, "{}{}", self.db.base_url(), join_path(&path))
    }
}

fn map_status(response: HttpResponse) -> Result<HttpResponse, FirebaseError> {
    let status = response.status();
    if (200..300).contains(&status) {
        return Ok(response);
    }
    let text = response.text();
    let message = serde_json::from_str::<JsonValue>(&text)
        .ok()
        .and_then(|body| {
            body.get("error")
                .and_then(JsonValue::as_str)
                .map(str::to_owned)
        })
        .unwrap_or(text);
    let code = match status {
        401 | 403 => ACCESS_DENIED,
        400 | 404 => INVALID_ARGUMENT,
        _ => NETWORK,
    };
    Err(FirebaseError::new(code, format!("{message} ({status})")))
}

fn parse_optional(text: &str) -> Result<Option<JsonValue>, FirebaseError> {
    if text.is_empty() || text == "null" {
        return Ok(None);
    }
    serde_json::from_str(text)
        .map(Some)
        .map_err(|_| FirebaseError::new(NETWORK, "the database sent invalid JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_firebase_core::FirebaseOptions;

    struct Never;
    impl crate::listener::StreamTransport for Never {
        fn open(
            &self,
            _request: HttpRequest,
            _sink: Arc<dyn crate::listener::StreamSink>,
        ) -> Box<dyn crate::listener::StreamTask> {
            unreachable!("no listener in these tests")
        }
    }

    fn db_with_token(token: Option<&str>) -> Arc<Database> {
        let app = nsh_firebase_core::initialize_app(FirebaseOptions::demo(), "db-unit").unwrap();
        let db = Database::from_app(&app, Arc::new(Never)).unwrap();
        db.set_auth_token(token.map(str::to_owned));
        db
    }

    #[test]
    fn the_url_carries_the_path_and_params_but_never_the_token() {
        let db = db_with_token(Some("tok"));
        let r#ref = db.r#ref("scores");
        let query = QueryParams {
            order_by: Some("score".to_owned()),
            limit_to_first: Some(2),
            ..QueryParams::default()
        };
        let r#ref = r#ref.order_by_child("score").limit_to_first(2);
        assert_eq!(
            r#ref.url(&query.encode().unwrap()),
            "http://127.0.0.1:19000/scores.json?orderBy=%22score%22&limitToFirst=2"
        );
        assert_eq!(r#ref.plain_url(), "http://127.0.0.1:19000/scores.json");
    }

    #[test]
    fn a_path_with_a_space_or_a_question_mark_is_percent_encoded() {
        let db = db_with_token(None);
        assert_eq!(
            db.r#ref("a b").plain_url(),
            "http://127.0.0.1:19000/a%20b.json"
        );
        assert_eq!(
            db.r#ref("a?b").plain_url(),
            "http://127.0.0.1:19000/a%3Fb.json"
        );
        assert_eq!(
            db.r#ref("a b/c?d").plain_url(),
            "http://127.0.0.1:19000/a%20b/c%3Fd.json"
        );
    }

    #[test]
    fn without_a_token_the_url_has_no_auth() {
        let db = db_with_token(None);
        assert_eq!(db.r#ref("").plain_url(), "http://127.0.0.1:19000/.json");
    }

    #[test]
    fn child_joins_paths_without_double_slashes() {
        let db = db_with_token(None);
        let root = db.r#ref("");
        assert_eq!(root.child("a/b").child("/c/").path, "a/b/c");
        assert_eq!(root.child("a").child("").path, "a");
    }

    #[test]
    fn the_root_ref_has_an_empty_path() {
        let db = db_with_token(None);
        assert_eq!(db.r#ref("/todos/").path, "todos");
    }

    fn response_of(status: u16, body: &str) -> HttpResponse {
        let mut response = HttpResponse::default();
        response.head.status = status;
        response.body = body.as_bytes().to_vec();
        response
    }

    #[test]
    fn permission_denied_maps_to_access_denied() {
        let error = map_status(response_of(403, r#"{"error":"permission_denied"}"#)).unwrap_err();
        assert_eq!(error.code, ACCESS_DENIED);
        assert_eq!(error.message, "permission_denied (403)");
    }

    #[test]
    fn a_wrong_request_is_invalid_argument_and_other_statuses_are_network() {
        assert_eq!(
            map_status(response_of(400, r#"{"error":"bad"}"#))
                .unwrap_err()
                .code,
            INVALID_ARGUMENT
        );
        assert_eq!(
            map_status(response_of(500, "boom")).unwrap_err().code,
            NETWORK
        );
        assert!(map_status(response_of(200, "ok")).is_ok());
    }

    #[test]
    fn a_null_body_reads_as_none_and_garbage_is_a_network_error() {
        assert_eq!(parse_optional("null").unwrap(), None);
        assert_eq!(parse_optional("").unwrap(), None);
        assert_eq!(parse_optional("5").unwrap(), Some(json_value(5)));
        assert_eq!(parse_optional("{bad").unwrap_err().code, NETWORK);
    }

    fn json_value(at: i64) -> JsonValue {
        serde_json::from_str(&at.to_string()).unwrap()
    }

    #[test]
    fn an_update_of_a_non_object_is_invalid_argument() {
        let error = poll_once(async {
            db_with_token(None)
                .r#ref("x")
                .update(&JsonValue::Number(1.into()))
                .await
                .unwrap_err()
        });
        assert_eq!(error.code, INVALID_ARGUMENT);
    }

    fn poll_once<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => panic!("the future must not wait here"),
        }
    }
}
