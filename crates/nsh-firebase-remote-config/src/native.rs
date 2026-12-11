use std::{
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_firebase_core::{
    FirebaseApp, FirebaseError, FirebaseHost, Subscription, WireCall,
    app::DEFAULT_APP,
    call, call_or, default_host,
    error::{INVALID_ARGUMENT, UNAVAILABLE},
    logging::{LogLevel, log},
    wire_gen::{
        RemoteConfigActivate, RemoteConfigActivateArgs, RemoteConfigConfigure,
        RemoteConfigConfigureArgs, RemoteConfigEnsureInitialized,
        RemoteConfigEnsureInitializedArgs, RemoteConfigFetch, RemoteConfigFetchAndActivate,
        RemoteConfigFetchAndActivateArgs, RemoteConfigFetchArgs, RemoteConfigGet,
        RemoteConfigGetAll, RemoteConfigGetAllArgs, RemoteConfigGetArgs, RemoteConfigGetDefaults,
        RemoteConfigGetDefaultsArgs, RemoteConfigInfo as InfoCall, RemoteConfigInfoArgs,
        RemoteConfigReset, RemoteConfigResetArgs, RemoteConfigSetCustomSignals,
        RemoteConfigSetCustomSignalsArgs, RemoteConfigSetDefaults, RemoteConfigSetDefaultsArgs,
        RemoteConfigSetDefaultsFromResource, RemoteConfigSetDefaultsFromResourceArgs,
        RemoteConfigStartUpdates, RemoteConfigStartUpdatesArgs, RemoteConfigStopUpdates,
        RemoteConfigStopUpdatesArgs, events,
    },
};
use serde_json::{Value as JsonValue, json};

use crate::{
    client::FetchAndActivateResult,
    codes::{STREAM_ERROR, THROTTLED},
    sync::lock,
    validate::{
        CustomSignals, RemoteConfigSettings, validate_key, validate_signals, validated_defaults,
        value_string,
    },
    value::{
        FETCH_FAILURE, FETCH_SUCCESS, FETCH_THROTTLED, NO_FETCH_YET, RemoteConfigInfo,
        RemoteConfigValue, ValueSource,
    },
};

pub const NATIVE_SET_DEFAULTS: &str = RemoteConfigSetDefaults::NAME;
pub const NATIVE_GET_DEFAULTS: &str = RemoteConfigGetDefaults::NAME;
pub const NATIVE_FETCH_AND_ACTIVATE: &str = RemoteConfigFetchAndActivate::NAME;
pub const NATIVE_GET: &str = RemoteConfigGet::NAME;

const NOT_NATIVE: &str = "ERR_NSH_FIREBASE_NOT_NATIVE";

pub(crate) fn is_not_native(error: &FirebaseError) -> bool {
    error.native_code.as_deref() == Some(NOT_NATIVE)
}

#[derive(Default)]
struct Memory {
    status: Option<&'static str>,
    fetch_time_ms: Option<u64>,
    settings: RemoteConfigSettings,
    defaults: BTreeMap<String, JsonValue>,
    values: BTreeMap<String, RemoteConfigValue>,
}

pub struct NativeRemoteConfig {
    host: Option<Arc<dyn FirebaseHost>>,
    app: String,
    memory: Mutex<Memory>,
}

impl NativeRemoteConfig {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self::build(Some(host), DEFAULT_APP)
    }

    pub fn for_app(host: Arc<dyn FirebaseHost>, app: &FirebaseApp) -> Self {
        Self::build(Some(host), &app.name)
    }

    pub(crate) fn tiered(app: &FirebaseApp) -> Self {
        Self::build(None, &app.name)
    }

    fn build(host: Option<Arc<dyn FirebaseHost>>, app: &str) -> Self {
        Self {
            host,
            app: app.to_owned(),
            memory: Mutex::default(),
        }
    }

    fn scope(&self) -> Option<String> {
        (self.app != DEFAULT_APP).then(|| self.app.clone())
    }

    async fn ask<C: WireCall>(&self, args: &C::Args) -> Result<C::Reply, FirebaseError> {
        match &self.host {
            Some(host) => call::<C>(host.as_ref(), args).await,
            None => {
                call_or::<C, _>(args, || async {
                    Err(FirebaseError {
                        code: UNAVAILABLE.to_owned(),
                        message: format!("nothing native answers {}", C::NAME),
                        native_code: Some(NOT_NATIVE.to_owned()),
                    })
                })
                .await
            }
        }
    }

    pub fn settings(&self) -> RemoteConfigSettings {
        lock(&self.memory).settings
    }

    pub async fn set_config_settings(
        &self,
        settings: RemoteConfigSettings,
    ) -> Result<(), FirebaseError> {
        let settings = settings.normalized();
        lock(&self.memory).settings = settings;
        self.ask::<RemoteConfigConfigure>(&RemoteConfigConfigureArgs {
            app: self.scope(),
            minimum_fetch_interval_ms: Some(millis(settings.minimum_fetch_interval)),
            fetch_timeout_ms: Some(millis(settings.fetch_timeout)),
        })
        .await
        .map(drop)
    }

    pub async fn set_defaults(&self, defaults: &JsonValue) -> Result<(), FirebaseError> {
        let kept = validated_defaults(defaults)?;
        self.ask::<RemoteConfigSetDefaults>(&RemoteConfigSetDefaultsArgs {
            app: self.scope(),
            map: defaults.clone(),
        })
        .await?;
        lock(&self.memory).defaults = kept;
        Ok(())
    }

    pub async fn get_defaults(&self) -> Result<JsonValue, FirebaseError> {
        let args = RemoteConfigGetDefaultsArgs { app: self.scope() };
        let reply = self.ask::<RemoteConfigGetDefaults>(&args).await?;
        match reply.get("map") {
            Some(map) if map.is_object() => Ok(map.clone()),
            _ => Ok(json!(reply)),
        }
    }

    pub async fn set_defaults_from_resource(&self, name: &str) -> Result<(), FirebaseError> {
        if name.is_empty() {
            let message = "the resource name is empty";
            return Err(FirebaseError::new(INVALID_ARGUMENT, message));
        }
        let args = RemoteConfigSetDefaultsFromResourceArgs {
            app: self.scope(),
            name: name.to_owned(),
        };
        self.ask::<RemoteConfigSetDefaultsFromResource>(&args)
            .await?;
        Ok(())
    }

    pub async fn ensure_initialized(&self) -> Result<(), FirebaseError> {
        let args = RemoteConfigEnsureInitializedArgs { app: self.scope() };
        self.ask::<RemoteConfigEnsureInitialized>(&args).await?;
        if let Err(error) = self.info().await {
            report("info", &error);
        }
        Ok(())
    }

    pub async fn info(&self) -> Result<RemoteConfigInfo, FirebaseError> {
        let args = RemoteConfigInfoArgs { app: self.scope() };
        let reply = self.ask::<InfoCall>(&args).await?;
        self.note_fetch(&reply.last_fetch_status, reply.fetch_time_ms);
        Ok(self.last_info())
    }

    pub async fn fetch(&self, expiration: Option<Duration>) -> Result<(), FirebaseError> {
        let args = RemoteConfigFetchArgs {
            app: self.scope(),
            expiration_seconds: expiration
                .map(|expiration| i64::try_from(expiration.as_secs()).unwrap_or(i64::MAX)),
        };
        let reply = self.ask::<RemoteConfigFetch>(&args).await;
        let reply = reply.inspect_err(|error| self.note_failure(error))?;
        self.note_fetch(&reply.last_fetch_status, reply.fetch_time_ms);
        Ok(())
    }

    pub async fn activate(&self) -> Result<bool, FirebaseError> {
        let args = RemoteConfigActivateArgs { app: self.scope() };
        let reply = self.ask::<RemoteConfigActivate>(&args).await?;
        Ok(reply.activated)
    }

    pub async fn fetch_and_activate(&self) -> Result<FetchAndActivateResult, FirebaseError> {
        let args = RemoteConfigFetchAndActivateArgs { app: self.scope() };
        let reply = self.ask::<RemoteConfigFetchAndActivate>(&args).await;
        let reply = reply.inspect_err(|error| self.note_failure(error))?;
        self.note_fetch(&reply.last_fetch_status, reply.fetch_time_ms);
        Ok(FetchAndActivateResult {
            activated: reply.activated,
            last_fetch_status: self.last_fetch_status(),
        })
    }

    pub async fn set_custom_signals(&self, signals: &CustomSignals) -> Result<(), FirebaseError> {
        validate_signals(signals)?;
        self.ask::<RemoteConfigSetCustomSignals>(&RemoteConfigSetCustomSignalsArgs {
            app: self.scope(),
            signals: json!(signals),
        })
        .await
        .map(drop)
    }

    pub async fn reset(&self) -> Result<(), FirebaseError> {
        let args = RemoteConfigResetArgs { app: self.scope() };
        self.ask::<RemoteConfigReset>(&args).await?;
        *lock(&self.memory) = Memory::default();
        Ok(())
    }

    pub async fn get_all(&self) -> Result<BTreeMap<String, RemoteConfigValue>, FirebaseError> {
        let args = RemoteConfigGetAllArgs { app: self.scope() };
        let reply = self.ask::<RemoteConfigGetAll>(&args).await?;
        let values: BTreeMap<String, RemoteConfigValue> = reply
            .values
            .into_iter()
            .map(|(key, value)| (key, value_of(Some(value.value), Some(&value.source))))
            .collect();
        lock(&self.memory).values = values.clone();
        Ok(values)
    }

    pub async fn get_value(&self, key: &str) -> Result<RemoteConfigValue, FirebaseError> {
        validate_key(key)?;
        let args = RemoteConfigGetArgs {
            app: self.scope(),
            key: key.to_owned(),
        };
        let reply = self.ask::<RemoteConfigGet>(&args).await?;
        Ok(value_of(reply.value, reply.source.as_deref()))
    }

    pub async fn get(&self, key: &str) -> Result<Option<String>, FirebaseError> {
        Ok(self.get_value(key).await?.into_option())
    }

    pub async fn get_string(&self, key: &str) -> Result<String, FirebaseError> {
        Ok(self.get_value(key).await?.as_string())
    }

    pub async fn get_boolean(&self, key: &str) -> Result<bool, FirebaseError> {
        Ok(self.get_value(key).await?.as_boolean())
    }

    pub async fn get_number(&self, key: &str) -> Result<f64, FirebaseError> {
        Ok(self.get_value(key).await?.as_number())
    }

    pub async fn start_updates(&self) -> Result<(), FirebaseError> {
        let args = RemoteConfigStartUpdatesArgs { app: self.scope() };
        self.ask::<RemoteConfigStartUpdates>(&args).await.map(drop)
    }

    pub async fn stop_updates(&self) -> Result<(), FirebaseError> {
        let args = RemoteConfigStopUpdatesArgs { app: self.scope() };
        self.ask::<RemoteConfigStopUpdates>(&args).await.map(drop)
    }

    pub fn last_fetch_status(&self) -> String {
        self.last_info().last_fetch_status
    }

    pub(crate) fn last_info(&self) -> RemoteConfigInfo {
        let memory = lock(&self.memory);
        RemoteConfigInfo {
            last_fetch_status: memory.status.unwrap_or(NO_FETCH_YET).to_owned(),
            fetch_time_ms: memory.fetch_time_ms,
        }
    }

    pub(crate) async fn remember(&self) {
        if let Err(error) = self.get_all().await {
            report("getAll", &error);
        }
    }

    pub(crate) fn known_value(&self, key: &str) -> RemoteConfigValue {
        let memory = lock(&self.memory);
        let known = memory.values.get(key);
        match (known, memory.defaults.get(key)) {
            (Some(value), _) if value.source() == ValueSource::Remote => value.clone(),
            (_, Some(value)) => RemoteConfigValue::new(value_string(value), ValueSource::Default),
            (Some(value), None) => value.clone(),
            (None, None) => RemoteConfigValue::unset(),
        }
    }

    pub(crate) fn known_values(&self) -> BTreeMap<String, RemoteConfigValue> {
        let keys: Vec<String> = {
            let memory = lock(&self.memory);
            let keys = memory.defaults.keys().chain(memory.values.keys());
            keys.cloned().collect()
        };
        keys.into_iter()
            .map(|key| {
                let value = self.known_value(&key);
                (key, value)
            })
            .collect()
    }

    pub(crate) fn hear(
        &self,
        on_updated: impl Fn(Vec<String>) + 'static,
        on_error: impl Fn(FirebaseError) + 'static,
    ) -> Subscription {
        let host = self.host.clone().unwrap_or_else(default_host);
        let app = self.app.clone();
        let updated = host.on(
            events::REMOTE_CONFIG_UPDATED,
            Rc::new(move |payload: &JsonValue| {
                let keys = payload.get("keys").and_then(JsonValue::as_array);
                if payload["app"] == app.as_str()
                    && let Some(keys) = keys
                {
                    on_updated(keys.iter().map(value_string).collect());
                }
            }),
        );
        let app = self.app.clone();
        let failed = host.on(
            events::REMOTE_CONFIG_UPDATE_ERROR,
            Rc::new(move |payload: &JsonValue| {
                if payload["app"] == app.as_str() {
                    let code = payload["code"].as_str().unwrap_or(STREAM_ERROR);
                    let message = payload["message"].as_str();
                    let message = message.unwrap_or("the update stream failed");
                    on_error(FirebaseError::new(code, message));
                }
            }),
        );
        Subscription::new(move || drop((updated, failed)))
    }

    fn note_fetch(&self, status: &str, fetch_time_ms: Option<i64>) {
        let mut memory = lock(&self.memory);
        memory.status = Some(match status {
            FETCH_SUCCESS => FETCH_SUCCESS,
            FETCH_FAILURE => FETCH_FAILURE,
            FETCH_THROTTLED | "throttle" => FETCH_THROTTLED,
            _ => NO_FETCH_YET,
        });
        let fetched_at = fetch_time_ms.and_then(|at| u64::try_from(at).ok());
        memory.fetch_time_ms = fetched_at.or(memory.fetch_time_ms);
    }

    fn note_failure(&self, error: &FirebaseError) {
        if !is_not_native(error) {
            lock(&self.memory).status = Some(if error.code == THROTTLED {
                FETCH_THROTTLED
            } else {
                FETCH_FAILURE
            });
        }
    }
}

fn value_of(value: Option<String>, source: Option<&str>) -> RemoteConfigValue {
    match (value, source) {
        (None, _) => RemoteConfigValue::unset(),
        (Some(value), Some("static")) => RemoteConfigValue::new(value, ValueSource::Static),
        (Some(value), Some("default")) => RemoteConfigValue::new(value, ValueSource::Default),
        (Some(value), _) => RemoteConfigValue::new(value, ValueSource::Remote),
    }
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn report(what: &str, error: &FirebaseError) {
    let message = format!("{what} failed: {}", error.code);
    log(LogLevel::Debug, "remote-config", &message);
}
