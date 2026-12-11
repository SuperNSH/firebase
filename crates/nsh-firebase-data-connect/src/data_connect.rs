use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    marker::PhantomData,
    pin::pin,
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use futures_util::future::{Either, select};
use nsh_core::{
    platform::HttpRequest,
    prelude::{Owner, spawn, timer, try_os},
};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, Subscription,
    error::{APP_DELETED, CANCELLED, TIMEOUT, UNAVAILABLE},
    send,
    stream::{PlatformTransport, StreamTransport},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value as JsonValue;

use crate::{
    cache::{CacheSettings, QueryCache, QueryFetchPolicy},
    connector::{CallerSdkType, Connector, ConnectorConfig, EmulatorSettings},
    error::{CACHE_MISS, CODEC_FAILED, DataConnectError, UNAUTHORIZED},
    stream::ConnectorStream,
    wire::{Operation, ServerResponse, response_for},
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
pub struct DataConnectSettings {
    pub cache: Option<CacheSettings>,
    pub sdk_type: CallerSdkType,
    pub transport: Option<Arc<dyn StreamTransport>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataSource {
    Cache,
    Server,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OperationResult<Data> {
    pub data: Data,
    pub source: DataSource,
}

pub type QueryResult<Data> = OperationResult<Data>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryOptions {
    pub fetch_policy: QueryFetchPolicy,
    pub timeout: Duration,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            fetch_policy: QueryFetchPolicy::default(),
            timeout: OPERATION_TIMEOUT,
        }
    }
}

type Update = Result<(ServerResponse, DataSource), FirebaseError>;
type Watcher = Rc<dyn Fn(Update)>;

struct LastResult {
    response: ServerResponse,
    source: DataSource,
    user: Option<String>,
}

struct Watched {
    operation: Rc<Operation>,
    watchers: RefCell<BTreeMap<u64, Watcher>>,
    request_id: RefCell<Option<String>>,
    last: RefCell<Option<LastResult>>,
    retried: Cell<bool>,
}

impl Watched {
    fn tell(&self, update: &Update) {
        let watchers: Vec<_> = self.watchers.borrow().values().cloned().collect();
        for watcher in watchers {
            watcher(update.clone());
        }
    }
}

struct Inner {
    connector: Rc<Connector>,
    stream: RefCell<Rc<ConnectorStream>>,
    cache: Option<QueryCache>,
    watched: RefCell<BTreeMap<String, Rc<Watched>>>,
    next_watcher: Cell<u64>,
    subscriptions: RefCell<Vec<Subscription>>,
}

#[derive(Clone)]
pub struct FirebaseDataConnect(Rc<Inner>);

thread_local! {
    static INSTANCES: RefCell<Vec<FirebaseDataConnect>> = const { RefCell::new(Vec::new()) };
}

pub fn get_data_connect(
    app: &Arc<FirebaseApp>,
    config: ConnectorConfig,
    settings: DataConnectSettings,
) -> FirebaseDataConnect {
    let known = INSTANCES.with_borrow(|instances| {
        instances
            .iter()
            .find(|known| Arc::ptr_eq(known.app(), app) && *known.config() == config)
            .cloned()
    });
    known.unwrap_or_else(|| {
        let instance = FirebaseDataConnect::new(app, config, settings);
        INSTANCES.with_borrow_mut(|instances| instances.push(instance.clone()));
        instance
    })
}

impl FirebaseDataConnect {
    fn new(app: &Arc<FirebaseApp>, config: ConnectorConfig, settings: DataConnectSettings) -> Self {
        let transport = settings
            .transport
            .unwrap_or_else(|| Arc::new(PlatformTransport));
        let connector = Rc::new(Connector::new(app, config, settings.sdk_type, transport));
        let inner = Rc::new(Inner {
            stream: RefCell::new(ConnectorStream::new(&connector)),
            cache: settings
                .cache
                .map(|cache| QueryCache::new(cache, &connector.scope())),
            connector,
            watched: RefCell::default(),
            next_watcher: Cell::new(0),
            subscriptions: RefCell::default(),
        });
        let (listening, deleting) = (Rc::downgrade(&inner), Rc::downgrade(&inner));
        let subscriptions = vec![
            app.on_auth_token_changed(move |token| {
                if let Some(inner) = listening.upgrade() {
                    inner.connector.set_user_of(token);
                    inner.stream().refresh_token();
                }
            }),
            app.on_delete(move || Inner::app_deleted(&deleting)),
        ];
        inner.subscriptions.replace(subscriptions);
        Self(inner)
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.0.connector.app
    }

    pub fn config(&self) -> &ConnectorConfig {
        &self.0.connector.config
    }

    pub fn use_data_connect_emulator(&self, host: &str, port: u16, settings: EmulatorSettings) {
        self.0.connector.use_emulator(host, port, settings);
        let watched: Vec<_> = self.0.watched.borrow().values().cloned().collect();
        let stream = self.0.stream();
        for watched in &watched {
            if let Some(request_id) = watched.request_id.take() {
                stream.unsubscribe(&request_id);
            }
        }
        let fresh = ConnectorStream::new(&self.0.connector);
        self.0.stream.replace(fresh);
        stream.dispose(&FirebaseError::new(
            CANCELLED,
            "the connection moved to the emulator",
        ));
        for watched in &watched {
            self.0.listen(watched);
        }
    }

    pub fn query<Data: DeserializeOwned>(
        &self,
        operation_name: &str,
        variables: &impl Serialize,
    ) -> Result<QueryRef<Data>, DataConnectError> {
        Ok(QueryRef {
            data_connect: self.clone(),
            operation: operation(operation_name, variables)?,
            data: PhantomData,
        })
    }

    pub fn mutation<Data: DeserializeOwned>(
        &self,
        operation_name: &str,
        variables: &impl Serialize,
    ) -> Result<MutationRef<Data>, DataConnectError> {
        Ok(MutationRef {
            data_connect: self.clone(),
            operation: operation(operation_name, variables)?,
            data: PhantomData,
        })
    }

    pub async fn execute_query<Data: DeserializeOwned>(
        &self,
        operation_name: &str,
        variables: &impl Serialize,
    ) -> Result<QueryResult<Data>, DataConnectError> {
        self.query(operation_name, variables)?.execute().await
    }

    pub async fn execute_mutation<Data: DeserializeOwned>(
        &self,
        operation_name: &str,
        variables: &impl Serialize,
    ) -> Result<OperationResult<Data>, DataConnectError> {
        self.mutation(operation_name, variables)?.execute().await
    }
}

fn operation(name: &str, variables: &impl Serialize) -> Result<Rc<Operation>, DataConnectError> {
    let variables = serde_json::to_value(variables)
        .map_err(|_| DataConnectError::new(CODEC_FAILED, "the variables could not be encoded"))?;
    Ok(Rc::new(Operation::new(name, variables)))
}

async fn within<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, FirebaseError>>,
) -> Result<T, FirebaseError> {
    match select(pin!(work), pin!(timer(limit * 1000))).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err(FirebaseError::new(
            TIMEOUT,
            format!("the operation timed out after {} ms", limit.as_millis()),
        )),
    }
}

impl Inner {
    fn app_deleted(this: &Weak<Self>) {
        let Some(inner) = this.upgrade() else {
            return;
        };
        let deleted = INSTANCES.with_borrow_mut(|instances| {
            instances
                .iter()
                .position(|known| Rc::ptr_eq(&known.0, &inner))
                .map(|index| instances.remove(index))
        });
        drop(deleted);
        inner.stream().dispose(&inner.deleted());
        inner.watched.take();
    }

    fn deleted(&self) -> FirebaseError {
        FirebaseError::new(
            APP_DELETED,
            format!("the app `{}` was deleted", self.connector.app.name),
        )
    }

    fn stream(&self) -> Rc<ConnectorStream> {
        Rc::clone(&self.stream.borrow())
    }

    fn cache_key(&self, operation: &Operation) -> String {
        format!("{} {}", self.connector.base_url(), operation.id)
    }

    fn read_cache(&self, operation: &Operation, allow_stale: bool) -> Option<ServerResponse> {
        self.cache
            .as_ref()?
            .read(
                self.connector.user().as_deref(),
                &self.cache_key(operation),
                allow_stale,
            )
            .map(ServerResponse::cached)
    }

    async fn fetch(
        &self,
        operation: &Rc<Operation>,
        is_mutation: bool,
        timeout: Duration,
    ) -> Result<ServerResponse, FirebaseError> {
        if try_os().is_none() {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "Data Connect needs a running app",
            ));
        }
        within(timeout, async {
            let token = self.connector.token().await?;
            let result = self.attempt(operation, is_mutation).await;
            match result {
                Err(error)
                    if error.code == CACHE_MISS
                        && self.connector.has_new_token(token.as_deref()).await =>
                {
                    self.attempt(operation, is_mutation).await
                }
                result => result,
            }
        })
        .await
    }

    async fn attempt(
        &self,
        operation: &Rc<Operation>,
        is_mutation: bool,
    ) -> Result<ServerResponse, FirebaseError> {
        let stream = self.stream();
        if stream.is_connected() {
            return stream.execute(operation, is_mutation).await;
        }
        let path = self.connector.path();
        let base = self.connector.base_url();
        let endpoint = if is_mutation {
            "executeMutation"
        } else {
            "executeQuery"
        };
        let mut body = operation.body();
        body["name"] = JsonValue::Null;
        let url = format!("{base}/v1/{path}:{endpoint}");
        let mut request = HttpRequest::post(url, body.to_string().into_bytes())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        for (name, value) in self.connector.headers().await? {
            request = request.header(name, value);
        }
        let response = send(request).await?;
        response_for(response.status(), &response.text())
    }

    fn publish(
        &self,
        operation: &Operation,
        response: &ServerResponse,
        source: DataSource,
        user: Option<String>,
    ) {
        let impacted = match &self.cache {
            Some(cache) if source == DataSource::Server && response.errors.is_empty() => {
                cache.write(user.as_deref(), &self.cache_key(operation), response)
            }
            _ => Default::default(),
        };
        if user != self.connector.user() {
            return;
        }
        let watched = self.watched.borrow().get(&operation.id).cloned();
        if let Some(watched) = watched {
            watched.last.replace(Some(LastResult {
                response: response.clone(),
                source,
                user,
            }));
            watched.tell(&Ok((response.clone(), source)));
        }
        if impacted.is_empty() {
            return;
        }
        let others: Vec<_> = self.watched.borrow().values().cloned().collect();
        for other in others {
            if impacted.contains(&self.cache_key(&other.operation))
                && let Some(fresh) = self.read_cache(&other.operation, true)
            {
                other.tell(&Ok((fresh, DataSource::Cache)));
            }
        }
    }

    fn watch(self: &Rc<Self>, operation: &Rc<Operation>, watcher: Watcher) -> Subscription {
        if self.connector.app.is_deleted() {
            watcher(Err(self.deleted()));
            return Subscription::none();
        }
        let key = self.next_watcher.get() + 1;
        self.next_watcher.set(key);
        let watched = Rc::clone(
            self.watched
                .borrow_mut()
                .entry(operation.id.clone())
                .or_insert_with(|| {
                    Rc::new(Watched {
                        operation: Rc::clone(operation),
                        watchers: RefCell::default(),
                        request_id: RefCell::default(),
                        last: RefCell::default(),
                        retried: Cell::new(false),
                    })
                }),
        );
        watched.watchers.borrow_mut().insert(key, watcher);
        self.greet(&watched, key);
        if watched.request_id.borrow().is_none() {
            self.listen(&watched);
        }
        let inner = Rc::downgrade(self);
        Subscription::new(move || {
            watched.watchers.borrow_mut().remove(&key);
            if let Some(inner) = inner.upgrade() {
                inner.leave(&watched);
            }
        })
    }

    fn leave(&self, watched: &Rc<Watched>) {
        if !watched.watchers.borrow().is_empty() {
            return;
        }
        if let Some(request_id) = watched.request_id.take() {
            self.stream().unsubscribe(&request_id);
        }
        let id = &watched.operation.id;
        let mut all = self.watched.borrow_mut();
        if all.get(id).is_some_and(|known| Rc::ptr_eq(known, watched)) {
            all.remove(id);
        }
    }

    fn greet(self: &Rc<Self>, watched: &Rc<Watched>, key: u64) {
        if try_os().is_none() {
            return;
        }
        let (inner, watched) = (Rc::clone(self), Rc::clone(watched));
        Owner::detached().run(|| {
            spawn(async move {
                if inner.connector.token().await.is_err() {
                    return;
                }
                let cached = inner.read_cache(&watched.operation, true);
                let first = cached
                    .map(|cached| (cached, DataSource::Cache))
                    .or_else(|| {
                        let last = watched.last.borrow();
                        last.as_ref()
                            .filter(|last| last.user == inner.connector.user())
                            .map(|last| (last.response.clone(), last.source))
                    });
                let watcher = watched.watchers.borrow().get(&key).cloned();
                if let (Some(watcher), Some(first)) = (watcher, first) {
                    watcher(Ok(first));
                }
            })
        });
    }

    fn listen(self: &Rc<Self>, watched: &Rc<Watched>) {
        let (inner, listening) = (Rc::downgrade(self), Rc::downgrade(watched));
        let request_id = self.stream().subscribe(
            &watched.operation,
            Rc::new(move |reply| {
                let (Some(inner), Some(watched)) = (inner.upgrade(), listening.upgrade()) else {
                    return;
                };
                match reply {
                    Ok(response) => {
                        watched.retried.set(false);
                        let user = inner.connector.user();
                        inner.publish(&watched.operation, &response, DataSource::Server, user);
                    }
                    Err(error) => {
                        watched.request_id.replace(None);
                        inner.lost(watched, error);
                    }
                }
            }),
        );
        watched.request_id.replace(Some(request_id));
    }

    fn lost(self: &Rc<Self>, watched: Rc<Watched>, error: FirebaseError) {
        if error.code != UNAUTHORIZED || watched.retried.replace(true) {
            watched.tell(&Err(error));
            return;
        }
        let inner = Rc::clone(self);
        Owner::detached().run(|| {
            spawn(async move {
                let token = inner.connector.token().await.unwrap_or_default();
                let is_fresh = inner.connector.has_new_token(token.as_deref()).await;
                if is_fresh && !watched.watchers.borrow().is_empty() {
                    inner.listen(&watched);
                } else {
                    watched.tell(&Err(error));
                }
            })
        });
    }
}

pub struct QueryRef<Data> {
    data_connect: FirebaseDataConnect,
    operation: Rc<Operation>,
    data: PhantomData<fn() -> Data>,
}

impl<Data: DeserializeOwned> QueryRef<Data> {
    pub fn operation_name(&self) -> &str {
        &self.operation.name
    }

    pub fn variables(&self) -> Option<&JsonValue> {
        self.operation.variables.as_ref()
    }

    pub async fn execute(&self) -> Result<QueryResult<Data>, DataConnectError> {
        self.execute_with(QueryOptions::default()).await
    }

    pub async fn execute_with(
        &self,
        options: QueryOptions,
    ) -> Result<QueryResult<Data>, DataConnectError> {
        let inner = &self.data_connect.0;
        if options.fetch_policy != QueryFetchPolicy::ServerOnly {
            let is_cache_only = options.fetch_policy == QueryFetchPolicy::CacheOnly;
            if inner.cache.is_some() {
                inner.connector.token().await?;
            }
            if let Some(cached) = inner.read_cache(&self.operation, is_cache_only) {
                return self.settle(&cached, DataSource::Cache);
            }
            if is_cache_only {
                return Err(DataConnectError::new(
                    CACHE_MISS,
                    "the cache has no answer to the query",
                ));
            }
        }
        let response = inner.fetch(&self.operation, false, options.timeout).await?;
        self.settle(&response, DataSource::Server)
    }

    pub fn subscribe(
        &self,
        listener: impl Fn(Result<QueryResult<Data>, DataConnectError>) + 'static,
    ) -> Subscription {
        self.data_connect.0.watch(
            &self.operation,
            Rc::new(move |update| {
                let result =
                    update
                        .map_err(DataConnectError::from)
                        .and_then(|(response, source)| {
                            let data = response.decode()?;
                            Ok(OperationResult { data, source })
                        });
                listener(result);
            }),
        )
    }

    fn settle(
        &self,
        response: &ServerResponse,
        source: DataSource,
    ) -> Result<QueryResult<Data>, DataConnectError> {
        let data = response.decode()?;
        let inner = &self.data_connect.0;
        inner.publish(&self.operation, response, source, inner.connector.user());
        Ok(OperationResult { data, source })
    }
}

pub struct MutationRef<Data> {
    data_connect: FirebaseDataConnect,
    operation: Rc<Operation>,
    data: PhantomData<fn() -> Data>,
}

impl<Data: DeserializeOwned> MutationRef<Data> {
    pub fn operation_name(&self) -> &str {
        &self.operation.name
    }

    pub fn variables(&self) -> Option<&JsonValue> {
        self.operation.variables.as_ref()
    }

    pub async fn execute(&self) -> Result<OperationResult<Data>, DataConnectError> {
        self.execute_within(OPERATION_TIMEOUT).await
    }

    pub async fn execute_within(
        &self,
        timeout: Duration,
    ) -> Result<OperationResult<Data>, DataConnectError> {
        let inner = &self.data_connect.0;
        let response = inner.fetch(&self.operation, true, timeout).await?;
        Ok(OperationResult {
            data: response.decode()?,
            source: DataSource::Server,
        })
    }
}
