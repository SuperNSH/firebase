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
    LogLevel, RequestHeaderOptions, Subscription, lock,
    logging::log,
    saved::{cache_room, remove_saved_except, token_subject},
    send,
};
use serde_json::{Value as JsonValue, json};

use crate::{
    bundle::LoadBundleTask,
    cache::{LocalCache, Overlaid, Unsent, unchanged, wire_doc},
    codec::{decode_fields, fields_from_json, fields_to_json, value_from_json},
    engine::ViewDoc,
    index_manager::{PersistentCacheIndexManager, parse_index_text},
    live::{existing_live, forget_live, live_of},
    matcher::{LiveDoc, LiveTarget},
    mock_token::MockUserToken,
    pipeline::PipelineSource,
    query::{Direction, Query, WhereOp},
    queue::offline,
    reference::{CollectionReference, DocumentReference},
    snapshot::StoredDocument,
    transaction::{Transaction, TransactionOptions, run_transaction},
    wire::{
        CANCELLED, DEFAULT_DATABASE, FAILED_PRECONDITION, Object, UNAVAILABLE, emulator_base,
        encode_path, encode_segment, ensure_ok, invalid_argument, invalid_response,
        is_missing_document, parse_body, parse_stream, path_from_name, split_collection_path,
        split_doc_path,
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
    user: Option<String>,
    cache_bytes: Option<usize>,
}

#[derive(Default)]
struct CacheSlot {
    cache: Option<LocalCache>,
    save_scheduled: bool,
}

thread_local! {
    static USER_WATCHES: RefCell<Vec<(Firestore, Subscription)>> = const { RefCell::new(Vec::new()) };
}

const MIN_CACHE_BYTES: i64 = 1_048_576;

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
        self.follow_user();
    }

    pub fn set_cache_size_bytes(&self, bytes: i64) -> Result<(), FirebaseError> {
        if bytes != -1 && bytes < MIN_CACHE_BYTES {
            return Err(invalid_argument(format!(
                "the cache size is at least {MIN_CACHE_BYTES} bytes, or -1 for no limit of its own"
            )));
        }
        let limit = usize::try_from(bytes).ok();
        if limit.is_some_and(|limit| limit > MAX_SAVED_BYTES) {
            log(
                LogLevel::Warn,
                "firestore",
                "the cache on this device never grows past 2 MiB",
            );
        }
        lock(&self.inner.state).cache_bytes = limit;
        Ok(())
    }

    pub fn terminate(&self) {
        lock(&self.inner.state).terminated = true;
        if let Some(live) = forget_live(self) {
            live.terminate();
        }
        USER_WATCHES.with_borrow_mut(|watches| watches.retain(|(known, _)| known != self));
        self.save_writes();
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
        if let Some(scope) = self.storage_scope() {
            Storage::remove_item(&format!("nsh.firebase.firestore.{scope}"));
            remove_saved_except(&format!("nsh.firebase.firestore.{scope}.user."), "");
            remove_saved_except(&format!("nsh.firebase.firestore-writes.{scope}.user."), "");
        }
        Ok(())
    }

    pub(crate) fn offline(&self) -> bool {
        existing_live(self).is_some_and(|live| !live.network_enabled())
    }

    fn storage_scope(&self) -> Option<String> {
        if !self.persistence_enabled() || engine_id().is_none() {
            return None;
        }
        Some(format!(
            "{}.{}.{}",
            self.inner.app.name,
            self.rest_base(),
            self.database_name()
        ))
    }

    pub(crate) fn user(&self) -> Option<String> {
        lock(&self.inner.state).user.clone()
    }

    fn known_user(&self) -> Option<String> {
        let manual = lock(&self.inner.state).auth_token.clone();
        match manual {
            Some(token) => Some(token_subject(Some(&token))),
            None => self
                .inner
                .app
                .announced_auth_token()
                .map(|token| token_subject(token.as_deref())),
        }
    }

    pub(crate) fn follow_user(&self) {
        self.watch_user();
        if let Some(user) = self.known_user() {
            self.set_user(user);
        }
    }

    pub(crate) async fn settle_user(&self) {
        self.follow_user();
        if self.known_user().is_none()
            && let Ok(token) = self.inner.app.auth_token(false).await
        {
            self.set_user(token_subject(token.as_deref()));
        }
    }

    fn watch_user(&self) {
        if engine_id().is_none() || self.is_terminated() {
            return;
        }
        if USER_WATCHES.with_borrow(|watches| watches.iter().any(|(known, _)| known == self)) {
            return;
        }
        let firestore = self.clone();
        let watch = self.inner.app.on_auth_token_changed(move |_| {
            let firestore = firestore.clone();
            detached(async move { firestore.follow_user() });
        });
        USER_WATCHES.with_borrow_mut(|watches| watches.push((self.clone(), watch)));
    }

    fn set_user(&self, user: String) {
        let previous = {
            let mut state = lock(&self.inner.state);
            if state.user.as_deref() == Some(user.as_str()) {
                return;
            }
            state.user.replace(user.clone())
        };
        let held = lock(&self.inner.cache).cache.take();
        let Some(previous) = previous else {
            if let Some(held) = held {
                self.update_cache(|cache| cache.merge(held));
                self.save_writes();
            }
            return;
        };
        if let Some(scope) = self.storage_scope() {
            if let Some(held) = held {
                write_saved(
                    format!("nsh.firebase.firestore-writes.{scope}.user.{previous}"),
                    held.writes_text(),
                );
            }
            remove_saved_except(
                &format!("nsh.firebase.firestore.{scope}.user."),
                &format!("nsh.firebase.firestore.{scope}.user.{user}"),
            );
        }
        if let Some(live) = existing_live(self) {
            live.cancel_waiters();
            let firestore = self.clone();
            detached(async move {
                if let Some(live) = existing_live(&firestore) {
                    live.user_changed();
                }
            });
        }
    }

    fn load_cache(&self) -> LocalCache {
        let mut cache = LocalCache::new(&self.database_name());
        let (Some(scope), Some(user)) = (self.storage_scope(), self.user()) else {
            return cache;
        };
        let key = format!("nsh.firebase.firestore.{scope}.user.{user}");
        let writes_key = format!("nsh.firebase.firestore-writes.{scope}.user.{user}");
        let legacy_key = format!("nsh.firebase.firestore.{scope}");
        let current = Storage::get_item(&key);
        let legacy = Storage::get_item(&legacy_key);
        let migrated = current.is_none() && legacy.is_some();
        if let Some(text) = current.or(legacy) {
            match serde_json::from_str::<JsonValue>(&text) {
                Ok(saved) => cache.restore(&saved),
                Err(_) => log(
                    LogLevel::Warn,
                    "firestore",
                    "the saved cache could not be read",
                ),
            }
        }
        if let Some(saved) = Storage::get_item(&writes_key)
            .and_then(|text| serde_json::from_str::<JsonValue>(&text).ok())
        {
            cache.restore_writes(&saved);
        }
        Storage::remove_item(&legacy_key);
        if migrated {
            write_saved(writes_key, cache.writes_text());
            write_saved(key, Some(cache.documents_text(MAX_SAVED_BYTES)));
        }
        cache
    }

    pub(crate) fn with_cache<R>(&self, change: impl FnOnce(&mut LocalCache) -> R) -> R {
        let (result, unsent) = {
            let mut slot = lock(&self.inner.cache);
            let cache = slot.cache.get_or_insert_with(|| self.load_cache());
            let result = change(cache);
            (result, cache.has_unsent())
        };
        if unsent && engine_id().is_some() && !self.is_terminated() {
            let firestore = self.clone();
            detached(async move {
                if !firestore.is_terminated() {
                    live_of(&firestore).adopt();
                }
            });
        }
        result
    }

    pub(crate) fn update_cache(&self, change: impl FnOnce(&mut LocalCache)) {
        self.with_cache(change);
        self.schedule_save();
    }

    pub(crate) fn take_unsent(&self) -> Vec<Unsent> {
        let mut slot = lock(&self.inner.cache);
        slot.cache
            .get_or_insert_with(|| self.load_cache())
            .take_unsent()
    }

    pub(crate) fn forget_unsent(&self, user: &str, key: &str) {
        let Some(scope) = self.storage_scope() else {
            return;
        };
        let writes_key = format!("nsh.firebase.firestore-writes.{scope}.user.{user}");
        let Some(saved) = Storage::get_item(&writes_key)
            .and_then(|text| serde_json::from_str::<JsonValue>(&text).ok())
        else {
            return;
        };
        let mut cache = LocalCache::new(&self.database_name());
        cache.restore_writes(&saved);
        let mut unsent = cache.take_unsent();
        unsent.retain(|(_, meta)| meta.key != key);
        cache.keep_unsent(unsent);
        write_saved(writes_key, cache.writes_text());
    }

    pub(crate) fn schedule_save(&self) {
        if self.storage_scope().is_none() {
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
        let (Some(scope), Some(user)) = (self.storage_scope(), self.user()) else {
            return;
        };
        let key = format!("nsh.firebase.firestore.{scope}.user.{user}");
        let limit = lock(&self.inner.state)
            .cache_bytes
            .map_or(MAX_SAVED_BYTES, |bytes| bytes.min(MAX_SAVED_BYTES));
        let room = cache_room(&key, limit);
        let text = match &lock(&self.inner.cache).cache {
            Some(cache) => cache.documents_text(room),
            None => return,
        };
        write_saved(key, Some(text));
    }

    pub(crate) fn save_writes(&self) {
        let (Some(scope), Some(user)) = (self.storage_scope(), self.user()) else {
            return;
        };
        let text = match &lock(&self.inner.cache).cache {
            Some(cache) => cache.writes_text(),
            None => return,
        };
        write_saved(
            format!("nsh.firebase.firestore-writes.{scope}.user.{user}"),
            text,
        );
    }

    pub(crate) fn cached_docs(&self, target: &LiveTarget) -> Vec<LiveDoc> {
        self.with_cache(|cache| match target {
            LiveTarget::Document(path) => {
                cache.lookup(path).flatten().cloned().into_iter().collect()
            }
            LiveTarget::Query { .. } => cache
                .query(target, &unchanged, &[])
                .into_iter()
                .map(|view| view.doc)
                .collect(),
        })
    }

    pub(crate) async fn begin_transaction(
        &self,
        user: Option<&str>,
    ) -> Result<String, FirebaseError> {
        let response = self
            .request_as(":beginTransaction", Some(&json!({})), user)
            .await?;
        let answer = parse_body(&ensure_ok(response)?.text())?;
        answer["transaction"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid_response("the server began a transaction without a name"))
    }

    pub(crate) async fn update_times(&self, paths: &[String]) -> Result<JsonValue, FirebaseError> {
        let results = self
            .stream("batchGet", &[], json!({ "documents": paths }))
            .await?;
        let mut times = Object::new();
        for result in &results {
            if let Some(name) = result.get("missing").and_then(JsonValue::as_str) {
                times.insert(name.to_owned(), JsonValue::Null);
            }
            if let Some(found) = result.get("found")
                && let Some(name) = found["name"].as_str()
            {
                times.insert(name.to_owned(), found["updateTime"].clone());
            }
        }
        Ok(JsonValue::Object(times))
    }

    pub(crate) async fn commit_as(
        &self,
        user: Option<&str>,
        writes: Vec<JsonValue>,
        transaction: Option<&str>,
    ) -> Result<Option<String>, FirebaseError> {
        self.assert_running()?;
        let mut body = json!({ "writes": writes });
        if let Some(transaction) = transaction {
            body["transaction"] = json!(transaction);
        }
        let response = ensure_ok(self.request_as(":commit", Some(&body), user).await?)?;
        let answer: JsonValue = serde_json::from_str(&response.text()).unwrap_or_default();
        Ok(answer["commitTime"].as_str().map(str::to_owned))
    }

    fn overlay(&self, path: &str, doc: Option<LiveDoc>) -> Overlaid {
        match existing_live(self) {
            Some(live) => live.overlay(path, doc),
            None => unchanged(path, doc),
        }
    }

    pub(crate) fn cached_document(&self, path: &str) -> Result<Option<Overlaid>, FirebaseError> {
        self.assert_running()?;
        self.follow_user();
        Ok(self.with_cache(|cache| cache.read(path, &|path, doc| self.overlay(path, doc))))
    }

    pub(crate) fn cached_query(&self, target: &LiveTarget) -> Result<Vec<ViewDoc>, FirebaseError> {
        self.assert_running()?;
        self.follow_user();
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
        let segments = split_doc_path(path)?;
        match self.get_doc_from_server(&segments).await {
            Err(error) if offline(&error) => {
                let cached = self.cached_document(&segments.join("/"))?;
                let Some(cached) = cached else {
                    return Err(error);
                };
                let data = cached
                    .doc
                    .map(|doc| StoredDocument::from_live(&doc, self))
                    .transpose()?;
                Ok(DocSnapshot {
                    exists: data.is_some(),
                    data: data
                        .map(|stored| fields_to_json(&stored.fields))
                        .transpose()?,
                })
            }
            result => result,
        }
    }

    async fn get_doc_from_server(&self, segments: &[String]) -> Result<DocSnapshot, FirebaseError> {
        let path = format!("/{}", encode_path(segments));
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
        self.settle_user().await;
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
        self.settle_user().await;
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
        self.commit_as(None, writes, None).await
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
        self.request_as(path, body, None).await
    }

    async fn request_as(
        &self,
        path: &str,
        body: Option<&JsonValue>,
        user: Option<&str>,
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
        let (response, renewable) = self.attempt(&url, body, user, false).await?;
        if response.status() == 401 && renewable {
            return Ok(self.attempt(&url, body, user, true).await?.0);
        }
        Ok(response)
    }

    async fn attempt(
        &self,
        url: &str,
        body: Option<&JsonValue>,
        user: Option<&str>,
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
        if let Some(user) = user {
            let sent = token_subject(own_token.as_deref().or_else(|| {
                headers
                    .iter()
                    .find(|(name, _)| name == "Authorization")
                    .and_then(|(_, value)| value.strip_prefix("Bearer "))
            }));
            if sent != user {
                if self.known_user().is_none() {
                    self.set_user(sent);
                }
                return Err(FirebaseError::new(CANCELLED, "the signed-in user changed"));
            }
        }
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

fn write_saved(key: String, text: Option<String>) {
    let Some(text) = text else {
        Storage::remove_item(&key);
        return;
    };
    if Storage::set_item(key, text).is_err() {
        log(
            LogLevel::Warn,
            "firestore",
            "the cache could not be saved on this device",
        );
    }
}
