use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_firebase_core::{
    FirebaseApp, FirebaseError, Subscription,
    error::{INVALID_ARGUMENT, UNAVAILABLE},
    logging::LogLevel,
    stream::{PlatformTransport, StreamTransport},
};
use serde_json::Value as JsonValue;

use crate::{
    client::{FetchAndActivateResult, RemoteConfig, RemoteConfigOptions},
    native::{NativeRemoteConfig, is_not_native},
    realtime::{ConfigUpdateObserver, Updates, host_owns, not_answered},
    rest::DEFAULT_NAMESPACE,
    state::FetchResponse,
    validate::{CustomSignals, RemoteConfigSettings, validate_key},
    value::{RemoteConfigInfo, RemoteConfigValue},
};

thread_local! {
    static CLIENTS: RefCell<Vec<Rc<RemoteConfigClient>>> = const { RefCell::new(Vec::new()) };
}

pub struct RemoteConfigClient {
    pure: Arc<RemoteConfig>,
    native: Option<Rc<NativeRemoteConfig>>,
    uses_native: Cell<bool>,
    updates: Rc<Updates>,
    initial_fetch_response: Option<FetchResponse>,
    _deletion: Subscription,
}

pub fn get_remote_config(app: &Arc<FirebaseApp>) -> Rc<RemoteConfigClient> {
    open(app, &RemoteConfigOptions::default())
}

pub fn get_remote_config_with(
    app: &Arc<FirebaseApp>,
    options: &RemoteConfigOptions,
) -> Result<Rc<RemoteConfigClient>, FirebaseError> {
    let initial = &options.initial_fetch_response;
    let is_another = |known: &RemoteConfigClient| known.initial_fetch_response != *initial;
    if initial.is_some() && started(app, options).is_some_and(|known| is_another(&known)) {
        return Err(FirebaseError::new(
            INVALID_ARGUMENT,
            "Remote Config already started with another initial_fetch_response",
        ));
    }
    Ok(open(app, options))
}

fn is_pure(options: &RemoteConfigOptions) -> bool {
    options.force_pure || options.template_id.is_some() || options.initial_fetch_response.is_some()
}

fn known(
    app: &Arc<FirebaseApp>,
    options: &RemoteConfigOptions,
    suits: impl Fn(&RemoteConfigClient) -> bool,
) -> Option<Rc<RemoteConfigClient>> {
    let namespace = options.template_id.as_deref().unwrap_or(DEFAULT_NAMESPACE);
    CLIENTS.with_borrow(|clients| {
        clients
            .iter()
            .find(|client| {
                Arc::ptr_eq(client.app(), app)
                    && client.pure.namespace() == namespace
                    && suits(client)
            })
            .map(Rc::clone)
    })
}

fn started(
    app: &Arc<FirebaseApp>,
    options: &RemoteConfigOptions,
) -> Option<Rc<RemoteConfigClient>> {
    known(app, options, |_| true)
}

fn open(app: &Arc<FirebaseApp>, options: &RemoteConfigOptions) -> Rc<RemoteConfigClient> {
    let pure_only = is_pure(options);
    if let Some(client) = known(app, options, |client| client.native.is_none() == pure_only) {
        return client;
    }
    let (pure, initial) = match started(app, options) {
        Some(client) => (
            Arc::clone(&client.pure),
            client.initial_fetch_response.clone(),
        ),
        None => (
            Arc::new(RemoteConfig::for_app(app, options)),
            options.initial_fetch_response.clone(),
        ),
    };
    let native = (!pure_only).then(|| NativeRemoteConfig::tiered(app));
    let client = Rc::new(RemoteConfigClient {
        initial_fetch_response: initial,
        ..RemoteConfigClient::with_parts(app, pure, native, Arc::new(PlatformTransport))
    });
    let deleted: Vec<Rc<RemoteConfigClient>> = CLIENTS.with_borrow_mut(|clients| {
        clients.push(Rc::clone(&client));
        let (deleted, kept) = clients
            .drain(..)
            .partition(|client| client.app().is_deleted());
        *clients = kept;
        deleted
    });
    drop(deleted);
    client
}

impl RemoteConfigClient {
    pub fn with_parts(
        app: &Arc<FirebaseApp>,
        pure: Arc<RemoteConfig>,
        native: Option<NativeRemoteConfig>,
        transport: Arc<dyn StreamTransport>,
    ) -> Self {
        let native = native.map(Rc::new);
        let updates = Updates::new(
            Arc::clone(app),
            Arc::clone(&pure),
            native.clone(),
            transport,
        );
        let closing = Rc::downgrade(&updates);
        let deletion = app.on_delete(move || {
            if let Some(updates) = closing.upgrade() {
                updates.close();
            }
        });
        Self {
            pure,
            native,
            uses_native: Cell::new(false),
            updates,
            initial_fetch_response: None,
            _deletion: deletion,
        }
    }

    async fn route<T>(
        &self,
        native: impl AsyncFnOnce(Rc<NativeRemoteConfig>) -> Result<T, FirebaseError>,
        pure: impl Future<Output = Result<T, FirebaseError>>,
    ) -> Result<T, FirebaseError> {
        let Some(sdk) = &self.native else {
            return pure.await;
        };
        match native(Rc::clone(sdk)).await {
            Err(error) if is_not_native(&error) => {}
            Err(error) if error.code == INVALID_ARGUMENT => return Err(error),
            result => {
                self.uses_native.set(true);
                return result;
            }
        }
        if host_owns(sdk).await {
            self.uses_native.set(true);
            return Err(not_answered());
        }
        self.uses_native.set(false);
        pure.await
    }

    fn in_use(&self) -> Option<&NativeRemoteConfig> {
        self.native.as_deref().filter(|_| self.uses_native.get())
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.updates.app
    }

    pub fn settings(&self) -> RemoteConfigSettings {
        self.pure.settings()
    }

    pub async fn set_config_settings(
        &self,
        settings: RemoteConfigSettings,
    ) -> Result<(), FirebaseError> {
        self.pure.set_config_settings(settings);
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.set_config_settings(settings).await;
        self.route(native, async { Ok(()) }).await
    }

    pub async fn set_defaults(&self, defaults: &JsonValue) -> Result<(), FirebaseError> {
        self.pure.set_defaults(defaults)?;
        let native = async |sdk: Rc<NativeRemoteConfig>| {
            sdk.set_defaults(defaults).await?;
            sdk.remember().await;
            Ok(())
        };
        self.route(native, async { Ok(()) }).await
    }

    pub async fn get_defaults(&self) -> Result<JsonValue, FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.get_defaults().await;
        let pure = async { Ok(self.pure.get_defaults()) };
        self.route(native, pure).await
    }

    pub async fn set_defaults_from_resource(&self, name: &str) -> Result<(), FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| {
            sdk.set_defaults_from_resource(name).await?;
            sdk.remember().await;
            Ok(())
        };
        let pure = async {
            Err(FirebaseError::new(
                UNAVAILABLE,
                "defaults come from a resource only through the native SDK",
            ))
        };
        self.route(native, pure).await
    }

    pub async fn ensure_initialized(&self) -> Result<(), FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| {
            sdk.ensure_initialized().await?;
            sdk.remember().await;
            Ok(())
        };
        self.route(native, async { Ok(()) }).await
    }

    pub async fn info(&self) -> Result<RemoteConfigInfo, FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.info().await;
        self.route(native, async { Ok(self.pure.info()) }).await
    }

    pub async fn fetch(&self) -> Result<(), FirebaseError> {
        self.fetch_with(None).await
    }

    pub async fn fetch_with(&self, expiration: Option<Duration>) -> Result<(), FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.fetch(expiration).await;
        self.route(native, self.pure.fetch(expiration)).await
    }

    pub async fn activate(&self) -> Result<bool, FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| {
            let activated = sdk.activate().await?;
            sdk.remember().await;
            Ok(activated)
        };
        self.route(native, async { Ok(self.pure.activate()) }).await
    }

    pub async fn fetch_and_activate(&self) -> Result<FetchAndActivateResult, FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| {
            let result = sdk.fetch_and_activate().await?;
            sdk.remember().await;
            Ok(result)
        };
        self.route(native, self.pure.fetch_and_activate()).await
    }

    pub async fn set_custom_signals(&self, signals: &CustomSignals) -> Result<(), FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.set_custom_signals(signals).await;
        let pure = async { self.pure.set_custom_signals(signals) };
        self.route(native, pure).await
    }

    pub async fn reset(&self) -> Result<(), FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.reset().await;
        self.route(native, async { Ok(()) }).await?;
        self.pure.reset();
        Ok(())
    }

    pub async fn fetch_value(&self, key: &str) -> Result<RemoteConfigValue, FirebaseError> {
        validate_key(key)?;
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.get_value(key).await;
        let pure = async { Ok(self.pure.get_value(key)) };
        self.route(native, pure).await
    }

    pub async fn fetch_all(&self) -> Result<BTreeMap<String, RemoteConfigValue>, FirebaseError> {
        let native = async |sdk: Rc<NativeRemoteConfig>| sdk.get_all().await;
        self.route(native, async { Ok(self.pure.get_all()) }).await
    }

    pub fn get_value(&self, key: &str) -> RemoteConfigValue {
        self.in_use()
            .map_or_else(|| self.pure.get_value(key), |sdk| sdk.known_value(key))
    }

    pub fn get_all(&self) -> BTreeMap<String, RemoteConfigValue> {
        self.in_use()
            .map_or_else(|| self.pure.get_all(), NativeRemoteConfig::known_values)
    }

    pub fn get_string(&self, key: &str) -> String {
        self.get_value(key).as_string()
    }

    pub fn get_boolean(&self, key: &str) -> bool {
        self.get_value(key).as_boolean()
    }

    pub fn get_number(&self, key: &str) -> f64 {
        self.get_value(key).as_number()
    }

    fn last_info(&self) -> RemoteConfigInfo {
        self.in_use()
            .map_or_else(|| self.pure.info(), NativeRemoteConfig::last_info)
    }

    pub fn last_fetch_status(&self) -> String {
        self.last_info().last_fetch_status
    }

    pub fn fetch_time_ms(&self) -> Option<u64> {
        self.last_info().fetch_time_ms
    }

    pub fn on_config_update(&self, observer: ConfigUpdateObserver) -> Subscription {
        self.updates.add(observer)
    }

    pub fn set_log_level(&self, level: LogLevel) {
        self.pure.set_log_level(level);
    }

    pub fn is_supported() -> bool {
        true
    }
}
