use std::{
    cell::RefCell,
    fmt,
    sync::{Arc, Mutex},
};

use nsh_core::{element::HttpResponse, platform::HttpRequest};
use nsh_firebase_core::{
    AuthScheme, EmulatedService, EmulatorEndpoint, FirebaseApp, FirebaseError, FirebaseService,
    RequestHeaderOptions, lock, send,
};
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::{decode_fields, fields_from_json, fields_to_json, value_from_json},
    live::{existing_live, forget_live, live_of},
    mock_token::MockUserToken,
    query::{Direction, Query, WhereOp},
    reference::{CollectionReference, DocumentReference},
    snapshot::StoredDocument,
    transaction::{Transaction, TransactionOptions, run_transaction},
    wire::{
        DEFAULT_DATABASE, FAILED_PRECONDITION, Object, UNAVAILABLE, emulator_base, encode_path,
        encode_segment, ensure_ok, invalid_argument, invalid_response, is_missing_document,
        parse_body, parse_stream, split_collection_path, split_doc_path,
    },
    write::{SetOptions, WriteBatch},
};

#[derive(Debug, Clone, PartialEq)]
pub struct DocSnapshot {
    pub exists: bool,
    pub data: Option<JsonValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueryDoc {
    pub id: String,
    pub data: JsonValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WhereFilter {
    pub field: String,
    pub op: WhereOp,
    pub value: JsonValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderBy {
    pub field: String,
    pub direction: Direction,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FirestoreQuery {
    pub collection_path: String,
    pub r#where: Option<WhereFilter>,
    pub order_by: Vec<OrderBy>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirestoreSettings {
    pub host: Option<String>,
    pub ssl: Option<bool>,
}

#[derive(Default)]
struct State {
    base: Option<String>,
    auth_token: Option<String>,
    terminated: bool,
}

struct Inner {
    app: Arc<FirebaseApp>,
    database_id: String,
    state: Mutex<State>,
}

#[derive(Clone)]
pub struct Firestore {
    inner: Arc<Inner>,
}

impl PartialEq for Firestore {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for Firestore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Firestore({})", self.database_name())
    }
}

thread_local! {
    static INSTANCES: RefCell<Vec<Firestore>> = const { RefCell::new(Vec::new()) };
}

pub fn get_firestore(app: &Arc<FirebaseApp>, database_id: Option<&str>) -> Firestore {
    let database_id = database_id.unwrap_or(DEFAULT_DATABASE);
    INSTANCES.with_borrow_mut(|instances| {
        instances.retain(|known| !known.inner.app.is_deleted() && !known.is_terminated());
        let found = instances
            .iter()
            .find(|known| {
                Arc::ptr_eq(&known.inner.app, app) && known.inner.database_id == database_id
            })
            .cloned();
        found.unwrap_or_else(|| {
            let firestore = Firestore::build(app, database_id, State::default());
            instances.push(firestore.clone());
            firestore
        })
    })
}

pub fn initialize_firestore(
    app: &Arc<FirebaseApp>,
    settings: &FirestoreSettings,
    database_id: Option<&str>,
) -> Result<Firestore, FirebaseError> {
    let firestore = get_firestore(app, database_id);
    firestore.settings(settings)?;
    Ok(firestore)
}

impl Firestore {
    pub fn new(app: &Arc<FirebaseApp>) -> Self {
        get_firestore(app, None)
    }

    fn build(app: &Arc<FirebaseApp>, database_id: &str, state: State) -> Self {
        Self {
            inner: Arc::new(Inner {
                app: Arc::clone(app),
                database_id: database_id.to_owned(),
                state: Mutex::new(state),
            }),
        }
    }

    pub fn with_rest_base(self, rest_base: impl Into<String>) -> Self {
        let state = State {
            base: Some(rest_base.into()),
            auth_token: lock(&self.inner.state).auth_token.clone(),
            terminated: false,
        };
        Self::build(&self.inner.app, &self.inner.database_id, state)
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.inner.app
    }

    pub fn database_id(&self) -> &str {
        &self.inner.database_id
    }

    pub fn database_name(&self) -> String {
        format!(
            "projects/{}/databases/{}",
            self.inner.app.options.project_id, self.inner.database_id
        )
    }

    pub fn rest_base(&self) -> String {
        if let Some(base) = lock(&self.inner.state).base.clone() {
            return base;
        }
        let app = &self.inner.app;
        let url = app.service_url(FirebaseService::Firestore, "");
        if url.starts_with("https://") && app.options.project_id.starts_with("demo-") {
            return emulator_base(None);
        }
        url
    }

    pub fn settings(&self, settings: &FirestoreSettings) -> Result<(), FirebaseError> {
        let Some(host) = &settings.host else {
            return Ok(());
        };
        if host.is_empty() {
            return Err(invalid_argument("the host of the settings is empty"));
        }
        let scheme = if settings.ssl.unwrap_or(true) {
            "https"
        } else {
            "http"
        };
        lock(&self.inner.state).base = Some(format!("{scheme}://{host}"));
        Ok(())
    }

    pub fn use_emulator(
        &self,
        host: &str,
        port: u16,
        mock_user_token: Option<MockUserToken>,
    ) -> Result<(), FirebaseError> {
        if let Some(user) = mock_user_token {
            let token = user.token(&self.inner.app.options.project_id)?;
            self.set_auth_token(Some(token));
        }
        lock(&self.inner.state).base = None;
        self.inner.app.connect_emulator(
            EmulatedService::Firestore,
            EmulatorEndpoint {
                host: Some(host.to_owned()),
                port,
            },
        );
        Ok(())
    }

    pub fn set_auth_token(&self, token: Option<String>) {
        lock(&self.inner.state).auth_token = token;
    }

    pub fn terminate(&self) {
        lock(&self.inner.state).terminated = true;
        if let Some(live) = forget_live(self) {
            live.terminate();
        }
    }

    pub fn is_terminated(&self) -> bool {
        lock(&self.inner.state).terminated
    }

    pub fn doc(&self, path: &str) -> Result<DocumentReference, FirebaseError> {
        Ok(DocumentReference::new(self.clone(), split_doc_path(path)?))
    }

    pub fn collection(&self, path: &str) -> Result<CollectionReference, FirebaseError> {
        let segments = split_collection_path(path)?;
        Ok(CollectionReference::new(self.clone(), segments))
    }

    pub fn collection_group(&self, collection_id: &str) -> Result<Query, FirebaseError> {
        if collection_id.is_empty() || collection_id.contains('/') {
            return Err(invalid_argument(
                "a collection group is named by one collection id, without a slash",
            ));
        }
        Ok(Query::of_group(self.clone(), collection_id))
    }

    pub fn batch(&self) -> WriteBatch {
        WriteBatch::new(self.clone())
    }

    pub async fn run_transaction<T>(
        &self,
        options: TransactionOptions,
        update: impl AsyncFnMut(&mut Transaction) -> Result<T, FirebaseError>,
    ) -> Result<T, FirebaseError> {
        run_transaction(self, options, update).await
    }

    pub async fn get_doc(&self, path: &str) -> Result<DocSnapshot, FirebaseError> {
        let path = format!("/{}", encode_path(&split_doc_path(path)?));
        let response = self.request(&path, None).await?;
        if is_missing_document(&response) {
            return Ok(DocSnapshot {
                exists: false,
                data: None,
            });
        }
        let document = parse_body(&ensure_ok(response)?.text())?;
        let fields = decode_fields(&document["fields"], self)?;
        Ok(DocSnapshot {
            exists: true,
            data: Some(fields_to_json(&fields)?),
        })
    }

    pub async fn set_doc(
        &self,
        path: &str,
        data: &JsonValue,
        merge: bool,
    ) -> Result<(), FirebaseError> {
        let options = if merge {
            SetOptions::Merge
        } else {
            SetOptions::Overwrite
        };
        let reference = self.doc(path)?;
        let data = fields_from_json(data, self)?;
        reference.set_with(&data, &options).await
    }

    pub async fn add_doc(
        &self,
        collection_path: &str,
        data: &JsonValue,
    ) -> Result<String, FirebaseError> {
        let collection = self.collection(collection_path)?;
        let reference = collection.add(&fields_from_json(data, self)?).await?;
        Ok(reference.id().to_owned())
    }

    pub async fn delete_doc(&self, path: &str) -> Result<(), FirebaseError> {
        self.doc(path)?.delete().await
    }

    pub async fn run_query(&self, query: &FirestoreQuery) -> Result<Vec<QueryDoc>, FirebaseError> {
        let mut built = self.collection(&query.collection_path)?.query();
        if let Some(filter) = &query.r#where {
            let value = value_from_json(&filter.value, self)?;
            built = built.r#where(&filter.field, filter.op, value)?;
        }
        for order in &query.order_by {
            built = built.order_by(&order.field, order.direction)?;
        }
        if let Some(limit) = query.limit {
            built = built.limit(limit)?;
        }
        let mut docs = Vec::new();
        for doc in built.get().await?.docs() {
            docs.push(QueryDoc {
                id: doc.id().to_owned(),
                data: fields_to_json(doc.data().unwrap_or(&Default::default()))?,
            });
        }
        Ok(docs)
    }

    pub(crate) async fn lookup(
        &self,
        references: &[&DocumentReference],
    ) -> Result<Vec<Option<StoredDocument>>, FirebaseError> {
        let names: Vec<String> = references
            .iter()
            .map(|reference| reference.name())
            .collect();
        let results = self
            .stream("batchGet", &[], json!({ "documents": names }))
            .await?;
        names
            .iter()
            .map(|name| {
                for result in &results {
                    if result.get("missing").is_some_and(|missing| missing == name) {
                        return Ok(None);
                    }
                    if let Some(found) = result.get("found")
                        && found["name"] == *name
                    {
                        return StoredDocument::from_wire(found, self).map(Some);
                    }
                }
                Err(invalid_response(
                    "the server left out a document it was asked for",
                ))
            })
            .collect()
    }

    pub(crate) async fn run_structured_query(
        &self,
        parent: &[String],
        structured_query: JsonValue,
    ) -> Result<Vec<StoredDocument>, FirebaseError> {
        let body = json!({ "structuredQuery": structured_query });
        self.stream("runQuery", parent, body)
            .await?
            .iter()
            .filter_map(|result| result.get("document"))
            .map(|document| StoredDocument::from_wire(document, self))
            .collect()
    }

    pub(crate) async fn run_aggregation(
        &self,
        parent: &[String],
        query: JsonValue,
    ) -> Result<JsonValue, FirebaseError> {
        let body = json!({ "structuredAggregationQuery": query });
        self.stream("runAggregationQuery", parent, body)
            .await?
            .iter()
            .filter_map(|result| result.get("result"))
            .map(|result| result["aggregateFields"].clone())
            .find(JsonValue::is_object)
            .ok_or_else(|| invalid_response("the aggregation answered without a result"))
    }

    pub(crate) async fn write(&self, writes: Vec<JsonValue>) -> Result<(), FirebaseError> {
        self.assert_running()?;
        live_of(self).write(writes).await
    }

    pub(crate) async fn commit(
        &self,
        writes: Vec<JsonValue>,
    ) -> Result<Option<String>, FirebaseError> {
        self.assert_running()?;
        if writes.is_empty() {
            return Ok(None);
        }
        let body = json!({ "writes": writes });
        let response = ensure_ok(self.request(":commit", Some(&body)).await?)?;
        let answer: JsonValue = serde_json::from_str(&response.text()).unwrap_or_default();
        Ok(answer["commitTime"].as_str().map(str::to_owned))
    }

    pub(crate) async fn listen_headers(
        &self,
        force_refresh: bool,
    ) -> Result<Vec<(String, String)>, FirebaseError> {
        let own_token = lock(&self.inner.state).auth_token.clone();
        let mut headers = self
            .inner
            .app
            .request_headers(RequestHeaderOptions {
                auth: own_token.is_none().then_some(AuthScheme::Bearer),
                force_refresh,
                ..RequestHeaderOptions::default()
            })
            .await?;
        if let Some(token) = own_token {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
        }
        let database = self.database_name();
        let params = format!("database={}", encode_segment(&database));
        headers.push(("google-cloud-resource-prefix".to_owned(), database));
        headers.push(("x-goog-request-params".to_owned(), params));
        Ok(headers)
    }

    async fn stream(
        &self,
        verb: &str,
        parent: &[String],
        body: JsonValue,
    ) -> Result<Vec<Object>, FirebaseError> {
        let path = if parent.is_empty() {
            format!(":{verb}")
        } else {
            format!("/{}:{verb}", encode_path(parent))
        };
        let response = ensure_ok(self.request(&path, Some(&body)).await?)?;
        parse_stream(verb, response.status(), &response.text())
    }

    async fn request(
        &self,
        path: &str,
        body: Option<&JsonValue>,
    ) -> Result<HttpResponse, FirebaseError> {
        self.assert_running()?;
        if existing_live(self).is_some_and(|live| !live.network_enabled()) {
            return Err(FirebaseError::new(UNAVAILABLE, "the network is disabled"));
        }
        let documents = encode_path(&[
            "projects".to_owned(),
            self.inner.app.options.project_id.clone(),
            "databases".to_owned(),
            self.inner.database_id.clone(),
            "documents".to_owned(),
        ]);
        let base = self.rest_base();
        let url = format!("{}/v1/{documents}{path}", base.trim_end_matches('/'));
        let (response, renewable) = self.attempt(&url, body, false).await?;
        if response.status() == 401 && renewable {
            return Ok(self.attempt(&url, body, true).await?.0);
        }
        Ok(response)
    }

    async fn attempt(
        &self,
        url: &str,
        body: Option<&JsonValue>,
        force_refresh: bool,
    ) -> Result<(HttpResponse, bool), FirebaseError> {
        let own_token = lock(&self.inner.state).auth_token.clone();
        let headers = self
            .inner
            .app
            .request_headers(RequestHeaderOptions {
                auth: own_token.is_none().then_some(AuthScheme::Bearer),
                force_refresh,
                ..RequestHeaderOptions::default()
            })
            .await?;
        let renewable = headers.iter().any(|(name, _)| name == "Authorization");
        let mut request = match body {
            Some(body) => HttpRequest::post(url, body.to_string().into_bytes())
                .header("Content-Type", "application/json"),
            None => HttpRequest::get(url),
        };
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(token) = own_token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        Ok((send(request).await?, renewable))
    }

    pub(crate) fn assert_running(&self) -> Result<(), FirebaseError> {
        if self.is_terminated() {
            return Err(FirebaseError::new(
                FAILED_PRECONDITION,
                "the Firestore instance was terminated",
            ));
        }
        Ok(())
    }
}
