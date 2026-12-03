use std::sync::{Arc, Mutex};

use nsh_core::element::HttpResponse;
use nsh_core::platform::HttpRequest;
use nsh_core::prelude::{cleanup, signal};
use nsh_core::time::unix_ms;
use nsh_firebase_core::{
    FirebaseApp, FirebaseError,
    error::{ACCESS_DENIED, INVALID_ARGUMENT, NETWORK},
    transport::send,
};
use serde_json::Value as JsonValue;

use crate::listener::{
    EngineReconnect, ListenHandle, ListenSignals, Listener, ReconnectClock, ReconnectPolicy,
    StreamTransport, start_listen,
};
use crate::push::push_id;
use crate::query::{Order, QueryParams, sort_children};

#[derive(Debug, Clone, PartialEq)]
pub struct TransactionResult {
    pub committed: bool,
    pub snapshot: Option<JsonValue>,
}

const MAX_TRANSACTION_ATTEMPTS: u32 = 25;

pub struct Database {
    base_url: String,
    auth_token: Mutex<Option<String>>,
    transport: Arc<dyn StreamTransport>,
}

impl Database {
    pub fn from_app(
        app: &FirebaseApp,
        transport: Arc<dyn StreamTransport>,
    ) -> Result<Arc<Self>, FirebaseError> {
        let base_url = app.options.database_base_url().ok_or_else(|| {
            FirebaseError::new(
                INVALID_ARGUMENT,
                "the app has no databaseUrl and no database emulator",
            )
        })?;
        Ok(Arc::new(Self {
            base_url,
            auth_token: Mutex::new(None),
            transport,
        }))
    }

    pub fn set_auth_token(&self, token: Option<String>) {
        *self.auth_token.lock().expect("auth token") = token;
    }

    fn auth(&self) -> Option<String> {
        self.auth_token.lock().expect("auth token").clone()
    }

    pub fn r#ref(self: &Arc<Self>, path: &str) -> DatabaseReference {
        DatabaseReference {
            db: Arc::clone(self),
            path: path.trim_matches('/').to_owned(),
            query: QueryParams::default(),
        }
    }
}

#[derive(Clone)]
pub struct DatabaseReference {
    db: Arc<Database>,
    path: String,
    query: QueryParams,
}

impl DatabaseReference {
    #[must_use = "a reference does nothing until a call runs"]
    pub fn child(&self, path: &str) -> Self {
        let path = path.trim_matches('/');
        let full = if self.path.is_empty() {
            path.to_owned()
        } else if path.is_empty() {
            self.path.clone()
        } else {
            format!("{}/{path}", self.path)
        };
        Self {
            db: Arc::clone(&self.db),
            path: full,
            query: self.query.clone(),
        }
    }

    fn url(&self, params: &[(String, String)]) -> String {
        let path = self
            .path
            .split('/')
            .map(crate::query::encode_component)
            .collect::<Vec<_>>()
            .join("/");
        let mut url = nsh_firebase_core::join_url(&self.db.base_url, &format!("{path}.json"));
        let mut query = params.to_vec();
        if let Some(token) = self.db.auth() {
            query.push(("auth".to_owned(), token));
        }
        if !query.is_empty() {
            let pairs: Vec<String> = query
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            url.push('?');
            url.push_str(&pairs.join("&"));
        }
        url
    }

    fn plain_url(&self) -> String {
        self.url(&[])
    }

    pub async fn get(&self) -> Result<Option<JsonValue>, FirebaseError> {
        let params = if self.query.is_empty() {
            Vec::new()
        } else {
            self.query.encode()?
        };
        let response = send(HttpRequest::get(self.url(&params))).await?;
        let response = map_status(response)?;
        let text = response.text();
        let Some(mut value) = parse_optional(&text)? else {
            return Ok(None);
        };
        if !self.query.is_empty() {
            sort_children(&mut value, &self.order());
        }
        Ok(Some(value))
    }

    fn order(&self) -> Order {
        self.query
            .order_by
            .as_deref()
            .map(Order::parse)
            .expect("a query with filters has an orderBy")
    }

    pub async fn set(&self, value: &JsonValue) -> Result<(), FirebaseError> {
        let body = serde_json::to_string(value).expect("a JSON value serializes");
        let response = send(HttpRequest::new("PUT", self.plain_url()).body(body)).await?;
        map_status(response)?;
        Ok(())
    }

    pub async fn update(&self, value: &JsonValue) -> Result<(), FirebaseError> {
        if !value.is_object() {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "update takes an object of relative paths to values",
            ));
        }
        let body = serde_json::to_string(value).expect("a JSON value serializes");
        let response = send(HttpRequest::new("PATCH", self.plain_url()).body(body)).await?;
        map_status(response)?;
        Ok(())
    }

    pub async fn remove(&self) -> Result<(), FirebaseError> {
        let response = send(HttpRequest::new("DELETE", self.plain_url())).await?;
        map_status(response)?;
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
        let url = self.plain_url();
        for _ in 0..MAX_TRANSACTION_ATTEMPTS {
            let response =
                send(HttpRequest::get(url.clone()).header("X-Firebase-ETag", "true")).await?;
            let response = map_status(response)?;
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
            let body = serde_json::to_string(&next).expect("a JSON value serializes");
            let response = send(
                HttpRequest::new("PUT", url.clone())
                    .body(body)
                    .header("if-match", etag),
            )
            .await?;
            if (200..300).contains(&response.status()) {
                return Ok(TransactionResult {
                    committed: true,
                    snapshot: parse_optional(&response.text())?,
                });
            }
            if response.status() == 412 {
                continue;
            }
            return Err(map_status(response).unwrap_err());
        }
        let snapshot = self.get().await?;
        Ok(TransactionResult {
            committed: false,
            snapshot,
        })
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
    pub fn start_at(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.start_at = Some(value.into()))
    }

    #[must_use]
    pub fn end_at(&self, value: impl Into<JsonValue>) -> Self {
        self.with_query(|query| query.end_at = Some(value.into()))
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

    fn with_query(&self, change: impl FnOnce(&mut QueryParams)) -> Self {
        let mut query = self.query.clone();
        change(&mut query);
        Self {
            db: Arc::clone(&self.db),
            path: self.path.clone(),
            query,
        }
    }

    pub fn listen(
        &self,
        reconnect: Arc<dyn ReconnectClock>,
        listener: Listener,
    ) -> Result<ListenHandle, FirebaseError> {
        let params = if self.query.is_empty() {
            Vec::new()
        } else {
            self.query.encode()?
        };
        Ok(start_listen(
            {
                let r#ref = self.clone();
                move || r#ref.stream_request(&params)
            },
            Arc::clone(&self.db.transport),
            reconnect,
            ReconnectPolicy::default(),
            listener,
        ))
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

    fn stream_request(&self, params: &[(String, String)]) -> HttpRequest {
        HttpRequest::get(self.url(params)).header("Accept", "text/event-stream")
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
    serde_json::from_str(text).map(Some).map_err(|error| {
        FirebaseError::new(NETWORK, format!("the database sent invalid JSON: {error}"))
    })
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
    fn the_url_carries_the_path_params_and_auth_in_order() {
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
            "http://127.0.0.1:19000/scores.json?orderBy=%22score%22&limitToFirst=2&auth=tok"
        );
        assert_eq!(
            r#ref.plain_url(),
            "http://127.0.0.1:19000/scores.json?auth=tok"
        );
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
