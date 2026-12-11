use std::{
    cell::RefCell,
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_core::{
    element::{HttpResponse, engine_id},
    platform::HttpRequest,
    prelude::{Owner, spawn, timer},
    storage::Storage,
};
use nsh_firebase_core::{
    AuthScheme, EmulatedService, EmulatorEndpoint, FirebaseApp, FirebaseError, FirebaseService,
    LogLevel, RequestHeaderOptions, lock, logging::log, send,
};
use serde_json::{Value as JsonValue, json};

use crate::{
    bundle::LoadBundleTask,
    cache::{LocalCache, Overlaid, unchanged, wire_doc},
    codec::{decode_fields, fields_from_json, fields_to_json, value_from_json},
    engine::ViewDoc,
    index_manager::{PersistentCacheIndexManager, parse_index_text},
    live::{existing_live, forget_live, live_of},
    matcher::{LiveDoc, LiveTarget},
    mock_token::MockUserToken,
    pipeline::PipelineSource,
    query::{Direction, Query, WhereOp},
    reference::{CollectionReference, DocumentReference},
    snapshot::StoredDocument,
    transaction::{Transaction, TransactionOptions, run_transaction},
    wire::{
        DEFAULT_DATABASE, FAILED_PRECONDITION, Object, UNAVAILABLE, emulator_base, encode_path,
        encode_segment, ensure_ok, invalid_argument, invalid_response, is_missing_document,
        parse_body, parse_stream, path_from_name, split_collection_path, split_doc_path,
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
    pub persistence: Option<bool>,
}

const SAVE_DELAY: Duration = Duration::from_millis(500);
// why: NSH Storage holds 5 MiB for the whole app.
const MAX_SAVED_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct State {
    base: Option<String>,
    auth_token: Option<String>,
    terminated: bool,
    memory_only: bool,
    index_auto_creation: bool,
}

#[derive(Default)]
struct CacheSlot {
    cache: Option<LocalCache>,
    save_scheduled: bool,
}

struct Inner {
    app: Arc<FirebaseApp>,
    database_id: String,
    state: Mutex<State>,
    cache: Mutex<CacheSlot>,
}

fn detached(work: impl Future<Output = ()> + 'static) {
    // why: NSH cancels a task with its component, and the cache outlives every component.
    Owner::detached().run(|| spawn(work));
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
                cache: Mutex::new(CacheSlot::default()),
            }),
        }
    }

    pub fn with_rest_base(self, rest_base: impl Into<String>) -> Self {
        let state = State {
            base: Some(rest_base.into()),
            auth_token: lock(&self.inner.state).auth_token.clone(),
            ..State::default()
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
        if let Some(persistence) = settings.persistence {
            lock(&self.inner.state).memory_only = !persistence;
        }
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
        self.save_cache();
    }

    pub fn persistence_enabled(&self) -> bool {
        !lock(&self.inner.state).memory_only
    }

    pub(crate) fn index_auto_creation(&self) -> bool {
        lock(&self.inner.state).index_auto_creation
    }

    pub(crate) fn set_index_auto_creation(&self, enabled: bool) {
        lock(&self.inner.state).index_auto_creation = enabled;
    }

    pub fn persistent_cache_index_manager(&self) -> Option<PersistentCacheIndexManager> {
        self.persistence_enabled()
            .then(|| PersistentCacheIndexManager::new(self.clone()))
    }

    pub async fn set_index_configuration(&self, configuration: &str) -> Result<(), FirebaseError> {
        self.assert_running()?;
        parse_index_text(configuration).map(|_| ())
    }

    pub fn pipeline(&self) -> PipelineSource {
        PipelineSource::new(self.clone())
    }

    pub fn load_bundle(&self, bundle: impl Into<Vec<u8>>) -> LoadBundleTask {
        LoadBundleTask::new(self.clone(), bundle.into())
    }

    pub async fn named_query(&self, name: &str) -> Result<Option<Query>, FirebaseError> {
        self.assert_running()?;
        let Some(record) = self.with_cache(|cache| cache.named_query(name).cloned()) else {
            return Ok(None);
        };
        let parent: Vec<String> = record
            .parent
            .split('/')
            .skip(5)
            .map(str::to_owned)
            .collect();
        Query::from_wire(self.clone(), parent, &record.query, record.limit_to_last).map(Some)
    }

    pub async fn clear_persistence(&self) -> Result<(), FirebaseError> {
        let used = existing_live(self).is_some() || lock(&self.inner.cache).cache.is_some();
        if !self.is_terminated() && used {
            return Err(FirebaseError::new(
                FAILED_PRECONDITION,
                "clearPersistence needs a Firestore that is terminated or not used yet",
            ));
        }
        lock(&self.inner.cache).cache = None;
        if let Some(key) = self.storage_key() {
            Storage::remove_item(&key);
        }
        Ok(())
    }

    pub(crate) fn offline(&self) -> bool {
        existing_live(self).is_some_and(|live| !live.network_enabled())
    }

    fn storage_key(&self) -> Option<String> {
        if !self.persistence_enabled() || engine_id().is_none() {
            return None;
        }
        Some(format!(
            "nsh.firebase.firestore.{}.{}.{}",
            self.inner.app.name,
            self.rest_base(),
            self.database_name()
        ))
    }

    fn load_cache(&self) -> (LocalCache, Vec<Vec<JsonValue>>) {
        let mut cache = LocalCache::new(&self.database_name());
        let Some(text) = self.storage_key().and_then(|key| Storage::get_item(&key)) else {
            return (cache, Vec::new());
        };
        match serde_json::from_str::<JsonValue>(&text) {
            Ok(saved) => cache.restore(&saved),
            Err(_) => log(
                LogLevel::Warn,
                "firestore",
                "the saved cache could not be read",
            ),
        }
        let writes = cache.take_saved_writes();
        (cache, writes)
    }

    pub(crate) fn with_cache<R>(&self, change: impl FnOnce(&mut LocalCache) -> R) -> R {
        let mut saved_writes = Vec::new();
        let result = {
            let mut slot = lock(&self.inner.cache);
            let cache = slot.cache.get_or_insert_with(|| {
                let (cache, writes) = self.load_cache();
                saved_writes = writes;
                cache
            });
            change(cache)
        };
        self.resend(saved_writes);
        result
    }

    pub(crate) fn update_cache(&self, change: impl FnOnce(&mut LocalCache)) {
        self.with_cache(change);
        self.schedule_save();
    }

    fn resend(&self, writes: Vec<Vec<JsonValue>>) {
        if writes.is_empty() || engine_id().is_none() || self.is_terminated() {
            return;
        }
        for batch in writes {
            let firestore = self.clone();
            detached(async move {
                let _ = firestore.write(batch).await;
            });
        }
    }

    pub(crate) fn schedule_save(&self) {
        if self.storage_key().is_none() {
            return;
        }
        if std::mem::replace(&mut lock(&self.inner.cache).save_scheduled, true) {
            return;
        }
        let firestore = self.clone();
        detached(async move {
            timer(SAVE_DELAY).await;
            lock(&firestore.inner.cache).save_scheduled = false;
            firestore.save_cache();
        });
    }

    fn save_cache(&self) {
        let Some(key) = self.storage_key() else {
            return;
        };
        let text = match &lock(&self.inner.cache).cache {
            Some(cache) => cache.trimmed(MAX_SAVED_BYTES),
            None => return,
        };
        if Storage::set_item(key, text).is_err() {
            log(
                LogLevel::Warn,
                "firestore",
                "the cache could not be saved on this device",
            );
        }
    }

    fn overlay(&self, path: &str, doc: Option<LiveDoc>) -> Overlaid {
        match existing_live(self) {
            Some(live) => live.overlay(path, doc),
            None => unchanged(path, doc),
        }
    }

    pub(crate) fn cached_document(&self, path: &str) -> Result<Option<Overlaid>, FirebaseError> {
        self.assert_running()?;
        Ok(self.with_cache(|cache| cache.read(path, &|path, doc| self.overlay(path, doc))))
    }

    pub(crate) fn cached_query(&self, target: &LiveTarget) -> Result<Vec<ViewDoc>, FirebaseError> {
        self.assert_running()?;
        let written = existing_live(self)
            .map(|live| live.written_paths())
            .unwrap_or_default();
        Ok(self.with_cache(|cache| {
            cache.query(target, &|path, doc| self.overlay(path, doc), &written)
        }))
    }

    pub(crate) async fn execute_pipeline(
        &self,
        body: JsonValue,
    ) -> Result<Vec<JsonValue>, FirebaseError> {
        let items = self.stream("executePipeline", &[], body).await?;
        Ok(items.into_iter().map(JsonValue::Object).collect())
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
        self.update_cache(|cache| {
            for result in &results {
                if let Ok(path) = path_from_name(result.get("missing").and_then(JsonValue::as_str))
                {
                    cache.remember(&path.join("/"), None);
                }
                if let Some(doc) = result.get("found").and_then(wire_doc) {
                    cache.remember(&doc.path.clone(), Some(doc));
                }
            }
        });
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
        let results = self.stream("runQuery", parent, body).await?;
        self.update_cache(|cache| {
            for doc in results
                .iter()
                .filter_map(|result| result.get("document").and_then(wire_doc))
            {
                cache.remember(&doc.path.clone(), Some(doc));
            }
        });
        results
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
