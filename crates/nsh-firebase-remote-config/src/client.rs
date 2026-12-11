use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_core::prelude::{timer, try_os};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError,
    logging::{LogLevel, log},
};
use nsh_firebase_installations::{EngineStore, Installations, KeyValueStore, get_installations};
use serde_json::Value as JsonValue;

use crate::{
    clock::{Clock, SystemClock},
    codes::{FETCH_FAILED, FETCH_TIMEOUT, FORBIDDEN, THROTTLED, UNAVAILABLE},
    rest::{self, DEFAULT_NAMESPACE, FetchReply},
    state::{Backoff, ConfigState, FetchResponse, state_key},
    sync::lock,
    template::parse_template,
    transport::Transport,
    validate::{
        CustomSignals, RemoteConfigSettings, merge_signals, validate_signals, validated_defaults,
        value_string,
    },
    value::{
        FETCH_FAILURE, FETCH_SUCCESS, FETCH_THROTTLED, RemoteConfigInfo, RemoteConfigValue,
        ValueSource,
    },
};

const THROTTLE_INTERVAL_MS: f64 = 1000.0;
const THROTTLING_STATUSES: [u16; 5] = [429, 500, 502, 503, 504];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchAndActivateResult {
    pub activated: bool,
    pub last_fetch_status: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemoteConfigOptions {
    pub template_id: Option<String>,
    pub initial_fetch_response: Option<FetchResponse>,
    pub force_pure: bool,
}

enum Source {
    Nothing,
    Template(Arc<dyn Transport>),
    Rest {
        app: Arc<FirebaseApp>,
        installations: Arc<Installations>,
        namespace: String,
    },
}

pub struct RemoteConfig {
    source: Source,
    clock: Arc<dyn Clock>,
    store: Option<Arc<dyn KeyValueStore>>,
    key: String,
    app_id: String,
    state: Mutex<ConfigState>,
    defaults: Mutex<BTreeMap<String, JsonValue>>,
    settings: Mutex<RemoteConfigSettings>,
    attempted_at_ms: Mutex<Option<u64>>,
    log_level: Mutex<LogLevel>,
}

impl RemoteConfig {
    pub fn new() -> Self {
        Self::with_parts(None, Arc::new(SystemClock))
    }

    pub fn with_transport(transport: Arc<dyn Transport>) -> Self {
        Self::with_parts(Some(transport), Arc::new(SystemClock))
    }

    pub fn with_parts(transport: Option<Arc<dyn Transport>>, clock: Arc<dyn Clock>) -> Self {
        let config = Self::build(
            transport.map_or(Source::Nothing, Source::Template),
            clock,
            None,
        );
        lock(&config.settings).minimum_fetch_interval = Duration::ZERO;
        config
    }

    pub fn for_app(app: &Arc<FirebaseApp>, options: &RemoteConfigOptions) -> Self {
        Self::for_app_with(app, options, Arc::new(EngineStore))
    }

    pub fn for_app_with(
        app: &Arc<FirebaseApp>,
        options: &RemoteConfigOptions,
        store: Arc<dyn KeyValueStore>,
    ) -> Self {
        let namespace = options.template_id.as_deref().unwrap_or(DEFAULT_NAMESPACE);
        let source = Source::Rest {
            app: Arc::clone(app),
            installations: get_installations(app),
            namespace: namespace.to_owned(),
        };
        let mut config = Self::build(source, Arc::new(SystemClock), Some(store));
        config.key = state_key(&app.name, namespace);
        config.app_id = app.options.app_id.clone();
        match &options.initial_fetch_response {
            Some(response) => config.start(response.clone()),
            None => config.load(),
        }
        config
    }

    fn build(source: Source, clock: Arc<dyn Clock>, store: Option<Arc<dyn KeyValueStore>>) -> Self {
        Self {
            source,
            clock,
            store,
            key: String::new(),
            app_id: String::new(),
            state: Mutex::default(),
            defaults: Mutex::default(),
            settings: Mutex::default(),
            attempted_at_ms: Mutex::default(),
            log_level: Mutex::new(LogLevel::Error),
        }
    }

    pub fn settings(&self) -> RemoteConfigSettings {
        *lock(&self.settings)
    }

    pub fn set_config_settings(&self, settings: RemoteConfigSettings) {
        *lock(&self.settings) = settings.normalized();
    }

    pub fn set_defaults(&self, defaults: &JsonValue) -> Result<(), FirebaseError> {
        let defaults = validated_defaults(defaults)?;
        *lock(&self.defaults) = defaults;
        Ok(())
    }

    pub fn get_defaults(&self) -> JsonValue {
        JsonValue::Object(lock(&self.defaults).clone().into_iter().collect())
    }

    pub fn get_value(&self, key: &str) -> RemoteConfigValue {
        if let Some(value) = lock(&self.state)
            .active
            .as_ref()
            .and_then(|active| active.get(key))
        {
            return RemoteConfigValue::new(value, ValueSource::Remote);
        }
        match lock(&self.defaults).get(key) {
            Some(value) => RemoteConfigValue::new(value_string(value), ValueSource::Default),
            None => RemoteConfigValue::unset(),
        }
    }

    pub fn get_all(&self) -> BTreeMap<String, RemoteConfigValue> {
        let mut keys: Vec<String> = lock(&self.defaults).keys().cloned().collect();
        if let Some(active) = &lock(&self.state).active {
            keys.extend(active.keys().cloned());
        }
        keys.into_iter()
            .map(|key| {
                let value = self.get_value(&key);
                (key, value)
            })
            .collect()
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.get_value(key).into_option()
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

    pub fn last_fetch_status(&self) -> String {
        lock(&self.state).status.clone()
    }

    pub fn last_fetch_time_ms(&self) -> Option<u64> {
        let attempted = *lock(&self.attempted_at_ms);
        attempted.or_else(|| self.fetch_time_ms())
    }

    pub fn fetch_time_ms(&self) -> Option<u64> {
        lock(&self.state).fetch_time_ms
    }

    pub fn info(&self) -> RemoteConfigInfo {
        RemoteConfigInfo {
            last_fetch_status: self.last_fetch_status(),
            fetch_time_ms: self.fetch_time_ms(),
        }
    }

    pub async fn fetch(&self, expiration: Option<Duration>) -> Result<(), FirebaseError> {
        let max_age = expiration.unwrap_or_else(|| self.settings().minimum_fetch_interval);
        self.refresh(max_age).await.map(drop)
    }

    pub fn activate(&self) -> bool {
        {
            let mut state = lock(&self.state);
            let Some(fetched) = &state.fetched else {
                return false;
            };
            let (Some(config), Some(e_tag)) = (&fetched.config, &fetched.e_tag) else {
                return false;
            };
            if state.active_etag.as_ref() == Some(e_tag) {
                return false;
            }
            let (config, e_tag) = (config.clone(), e_tag.clone());
            state.active_version = fetched.template_version;
            state.active = Some(config);
            state.active_etag = Some(e_tag);
        }
        self.save();
        true
    }

    pub async fn fetch_and_activate(&self) -> Result<FetchAndActivateResult, FirebaseError> {
        self.fetch(None).await?;
        Ok(FetchAndActivateResult {
            activated: self.activate(),
            last_fetch_status: self.last_fetch_status(),
        })
    }

    pub fn set_custom_signals(&self, signals: &CustomSignals) -> Result<(), FirebaseError> {
        validate_signals(signals)?;
        {
            let mut state = lock(&self.state);
            state.signals = merge_signals(&state.signals, signals)?;
        }
        self.save();
        Ok(())
    }

    pub fn reset(&self) {
        *lock(&self.state) = ConfigState::default();
        lock(&self.defaults).clear();
        *lock(&self.settings) = RemoteConfigSettings::default();
        *lock(&self.attempted_at_ms) = None;
        self.save();
    }

    pub fn set_log_level(&self, level: LogLevel) {
        *lock(&self.log_level) = level;
    }

    pub(crate) fn namespace(&self) -> &str {
        match &self.source {
            Source::Rest { namespace, .. } => namespace,
            _ => DEFAULT_NAMESPACE,
        }
    }

    pub(crate) fn state(&self) -> ConfigState {
        lock(&self.state).clone()
    }

    pub(crate) fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    pub(crate) fn set_realtime_backoff(&self, backoff: Option<Backoff>) {
        lock(&self.state).realtime = backoff;
        self.save();
    }

    pub(crate) fn debug(&self, message: &str) {
        if *lock(&self.log_level) <= LogLevel::Debug {
            log(LogLevel::Debug, "remote-config", message);
        }
    }

    fn start(&self, response: FetchResponse) {
        *lock(&self.state) = ConfigState {
            status: FETCH_SUCCESS.to_owned(),
            fetch_time_ms: Some(self.now_ms()),
            active: Some(response.config.clone().unwrap_or_default()),
            active_etag: response.e_tag.clone(),
            active_version: response.template_version,
            fetched: Some(response),
            ..ConfigState::default()
        };
        self.save();
    }

    fn load(&self) {
        let record = self.store.as_ref().and_then(|store| store.get(&self.key));
        if let Some(state) = record.and_then(|text| ConfigState::decode(&self.app_id, &text)) {
            *lock(&self.state) = state;
        }
    }

    fn save(&self) {
        if let Some(store) = &self.store {
            let record = lock(&self.state).encode(&self.app_id);
            store.set(&self.key, record);
        }
    }

    fn fresh_response(&self, max_age: Duration) -> Option<FetchResponse> {
        let state = lock(&self.state);
        let age = self.now_ms().checked_sub(state.fetch_time_ms?)?;
        (u128::from(age) < max_age.as_millis())
            .then(|| state.fetched.clone())
            .flatten()
    }

    pub(crate) async fn refresh(&self, max_age: Duration) -> Result<FetchResponse, FirebaseError> {
        if matches!(self.source, Source::Nothing) {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "this client has neither an app nor a transport to fetch with",
            ));
        }
        if let Some(fresh) = self.fresh_response(max_age) {
            self.debug("the fetched config is recent enough; nothing was fetched");
            lock(&self.state).status = FETCH_SUCCESS.to_owned();
            return Ok(fresh);
        }
        match self.fetch_once().await {
            Ok(response) => Ok(response),
            Err(error) => {
                let status = if error.code == THROTTLED {
                    FETCH_THROTTLED
                } else {
                    FETCH_FAILURE
                };
                lock(&self.state).status = status.to_owned();
                *lock(&self.attempted_at_ms) = Some(self.now_ms());
                self.save();
                Err(error)
            }
        }
    }

    async fn fetch_once(&self) -> Result<FetchResponse, FirebaseError> {
        let state = self.state();
        if let Some(throttle) = state.throttle
            && self.now_ms() < throttle.end_ms
        {
            let end = throttle.end_ms;
            return Err(FirebaseError::new(
                THROTTLED,
                format!("the service asked to wait; fetch again after {end}"),
            ));
        }
        let e_tag = state.fetched.and_then(|fetched| fetched.e_tag);
        let timeout = self.settings().fetch_timeout;
        let reply = within(timeout, self.ask(e_tag.as_deref(), &state.signals)).await??;
        self.accept(reply)
    }

    async fn ask(
        &self,
        e_tag: Option<&str>,
        signals: &BTreeMap<String, String>,
    ) -> Result<FetchReply, FirebaseError> {
        match &self.source {
            Source::Rest {
                app,
                installations,
                namespace,
            } => rest::fetch(app, installations, namespace, e_tag, signals).await,
            Source::Template(transport) => fetch_template(transport.as_ref()).await,
            Source::Nothing => Err(FirebaseError::new(UNAVAILABLE, "there is nothing to ask")),
        }
    }

    fn accept(&self, reply: FetchReply) -> Result<FetchResponse, FirebaseError> {
        let now_ms = self.now_ms();
        let FetchReply {
            response,
            retry_after_ms,
        } = reply;
        let status = response.status;
        if status != 200 && status != 304 {
            if THROTTLING_STATUSES.contains(&status) {
                let mut state = lock(&self.state);
                let failures = state.throttle.map_or(0, |throttle| throttle.failures);
                let mut throttle = Backoff::after(failures, THROTTLE_INTERVAL_MS, now_ms);
                throttle.end_ms = throttle.end_ms.max(now_ms.saturating_add(retry_after_ms));
                state.throttle = Some(throttle);
            }
            return Err(status_error(status));
        }
        {
            let mut state = lock(&self.state);
            state.throttle = None;
            state.status = FETCH_SUCCESS.to_owned();
            state.fetch_time_ms = Some(now_ms);
            if status == 200 {
                state.fetched = Some(response.clone());
            }
        }
        *lock(&self.attempted_at_ms) = Some(now_ms);
        self.save();
        Ok(response)
    }
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self::new()
    }
}

async fn fetch_template(transport: &dyn Transport) -> Result<FetchReply, FirebaseError> {
    let template = parse_template(&transport.fetch_template().await?)?;
    let config = template.resolved_values();
    let version = template
        .version
        .as_ref()
        .map(|version| value_string(&version["versionNumber"]));
    Ok(FetchReply {
        response: FetchResponse {
            status: 200,
            e_tag: Some(serde_json::json!(config).to_string()),
            config: Some(config),
            template_version: version
                .and_then(|version| version.parse().ok())
                .unwrap_or(0),
            ..FetchResponse::default()
        },
        retry_after_ms: 0,
    })
}

fn status_error(status: u16) -> FirebaseError {
    let code = match status {
        429 => THROTTLED,
        403 => FORBIDDEN,
        _ => FETCH_FAILED,
    };
    FirebaseError::new(
        code,
        format!("the Remote Config service replied with HTTP status {status}"),
    )
}

async fn within<T>(timeout: Duration, work: impl Future<Output = T>) -> Result<T, FirebaseError> {
    if try_os().is_none() {
        return Ok(work.await);
    }
    tokio::select! {
        biased;
        result = work => Ok(result),
        () = timer(timeout) => Err(FirebaseError::new(
            FETCH_TIMEOUT,
            "the Remote Config service did not answer in time",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::{
        native::{
            NATIVE_FETCH_AND_ACTIVATE, NATIVE_GET, NATIVE_GET_DEFAULTS, NATIVE_SET_DEFAULTS,
            NativeRemoteConfig,
        },
        value::NO_FETCH_YET,
    };
    use nsh_firebase_core::error::HOST_ERROR;
    use nsh_firebase_core::{FirebaseHost, error::INVALID_ARGUMENT};
    use serde_json::json;
    use std::{collections::BTreeMap, future::Future, pin::Pin};

    fn pure() -> RemoteConfig {
        RemoteConfig::with_parts(None, Arc::new(ManualClock::new(1_000)))
    }

    #[test]
    fn defaults_round_trip_and_replace() {
        let config = pure();
        config
            .set_defaults(&json!({"welcome_message": "hello", "tip_amount": 10, "dark": false}))
            .unwrap();
        assert_eq!(
            config.get_defaults(),
            json!({"welcome_message": "hello", "tip_amount": 10, "dark": false})
        );
        config.set_defaults(&json!({"only": "this"})).unwrap();
        assert_eq!(config.get_defaults(), json!({"only": "this"}));
    }

    #[test]
    fn invalid_defaults_are_refused_before_any_state_changes() {
        let config = pure();
        config.set_defaults(&json!({"ok": "yes"})).unwrap();
        for bad in [
            json!("nope"),
            json!([1]),
            json!({"nested": {}}),
            json!({"none": null}),
        ] {
            let error = config.set_defaults(&bad).unwrap_err();
            assert_eq!(error.code, INVALID_ARGUMENT, "for {bad}");
        }
        assert_eq!(config.get_defaults(), json!({"ok": "yes"}));
    }

    #[test]
    fn typed_reads_coerce_the_web_sdk_way() {
        let config = pure();
        config
            .set_defaults(&json!({
                "truthy": "TRUE",
                "truthy_on": "on",
                "falsy": "0",
                "numeric": "3.5",
                "not_a_number": "abc",
                "nan_like": "NaN",
            }))
            .unwrap();
        assert_eq!(config.get_string("truthy"), "TRUE");
        assert!(config.get_boolean("truthy"));
        assert!(config.get_boolean("truthy_on"));
        assert!(!config.get_boolean("falsy"));
        assert_eq!(config.get_number("numeric"), 3.5);
        assert_eq!(config.get_number("not_a_number"), 0.0);
        assert_eq!(config.get_number("nan_like"), 0.0);
        assert_eq!(config.get_string("missing"), "");
        assert!(!config.get_boolean("missing"));
        assert_eq!(config.get_number("missing"), 0.0);
        assert_eq!(config.get("missing"), None);
    }

    fn template_transport(document: JsonValue) -> Arc<dyn Transport> {
        Arc::new(StaticTransport { document })
    }

    struct StaticTransport {
        document: JsonValue,
    }

    impl Transport for StaticTransport {
        fn fetch_template<'a>(
            &'a self,
        ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + 'a>> {
            Box::pin(async move { Ok(self.document.clone()) })
        }
    }

    fn realistic_document() -> JsonValue {
        serde_json::json!({
            "conditions": [
                {"name": "ios_users", "expression": "device.os == 'ios'", "tagColor": "BLUE"},
                {"name": "beta_cohort", "expression": "user.property('cohort') == 'beta'"}
            ],
            "parameters": {
                "welcome_message": {
                    "defaultValue": {"value": "Welcome to nsh-firebase"},
                    "conditionalValues": {"ios_users": {"value": "Welcome, iOS user"}}
                },
                "feature_flag_dark_mode": {"defaultValue": {"value": "true"}},
                "tip_amount": {"defaultValue": {"value": "25"}, "valueType": "NUMBER"},
                "rollout_copy": {
                    "defaultValue": {"useInAppDefault": true},
                    "conditionalValues": {"beta_cohort": {"value": "beta copy"}}
                },
                "ml_prompt": {"defaultValue": {"personalizationValue": {"personalizationId": "53"}}}
            },
            "parameterGroups": {
                "checkout": {
                    "description": "Checkout tuning",
                    "parameters": {"checkout_button_label": {"defaultValue": {"value": "Pay now"}}}
                }
            },
            "version": {
                "versionNumber": "12",
                "updateOrigin": "CONSOLE",
                "updateTime": "2026-11-01T10:00:00.000000Z"
            }
        })
    }

    #[test]
    fn a_realistic_template_parses_and_resolves_defaults_only() {
        let template = parse_template(&realistic_document()).unwrap();
        assert_eq!(template.conditions.len(), 2);
        assert_eq!(template.conditions[0].name, "ios_users");
        assert_eq!(template.conditions[0].tag_color.as_deref(), Some("BLUE"));
        assert_eq!(template.parameters.len(), 6);
        assert_eq!(
            template.parameters["welcome_message"].conditional_values["ios_users"],
            "Welcome, iOS user"
        );
        assert_eq!(
            template.resolved_values(),
            BTreeMap::from([
                ("checkout_button_label".to_owned(), "Pay now".to_owned()),
                ("feature_flag_dark_mode".to_owned(), "true".to_owned()),
                ("tip_amount".to_owned(), "25".to_owned()),
                (
                    "welcome_message".to_owned(),
                    "Welcome to nsh-firebase".to_owned()
                ),
            ]),
            "conditions are not evaluated, useInAppDefault and dynamic values stay unset"
        );
        assert_eq!(
            template
                .version
                .as_ref()
                .and_then(|version| version["versionNumber"].as_str()),
            Some("12")
        );
    }

    #[tokio::test]
    async fn activation_overrides_defaults_and_conditions_stay_unevaluated() {
        let clock = Arc::new(ManualClock::new(1_000));
        let config = RemoteConfig::with_parts(
            Some(template_transport(realistic_document())),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        config
            .set_defaults(&json!({
                "welcome_message": "default hello",
                "rollout_copy": "app default copy",
                "ml_prompt": "default prompt",
                "only_default": "kept",
            }))
            .unwrap();
        let result = config.fetch_and_activate().await.unwrap();
        assert_eq!(
            result,
            FetchAndActivateResult {
                activated: true,
                last_fetch_status: FETCH_SUCCESS.to_owned(),
            }
        );
        assert_eq!(
            config.get_string("welcome_message"),
            "Welcome to nsh-firebase"
        );
        assert!(config.get_boolean("feature_flag_dark_mode"));
        assert_eq!(config.get_number("tip_amount"), 25.0);
        assert_eq!(config.get_string("checkout_button_label"), "Pay now");
        assert_eq!(
            config.get_string("rollout_copy"),
            "app default copy",
            "useInAppDefault falls back to the app default"
        );
        assert_eq!(
            config.get_string("ml_prompt"),
            "default prompt",
            "a dynamic value falls back to the app default"
        );
        assert_eq!(config.get("only_default"), Some("kept".to_owned()));
        assert_eq!(config.last_fetch_status(), FETCH_SUCCESS);
        assert_eq!(config.last_fetch_time_ms(), Some(1_000));
    }

    #[tokio::test]
    async fn fetch_without_an_app_or_a_transport_is_unavailable() {
        let config = pure();
        let error = config.fetch_and_activate().await.unwrap_err();
        assert_eq!(error.code, UNAVAILABLE);
        assert_eq!(config.last_fetch_status(), NO_FETCH_YET);
        assert_eq!(config.last_fetch_time_ms(), None);
    }

    struct RefusingTransport;

    impl Transport for RefusingTransport {
        fn fetch_template<'a>(
            &'a self,
        ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + 'a>> {
            Box::pin(async move {
                Err(FirebaseError::new(
                    nsh_firebase_core::error::NETWORK,
                    "HTTP 401: the backend refused the fake project",
                ))
            })
        }
    }

    #[tokio::test]
    async fn a_refusing_backend_records_failure_and_rejects() {
        let clock = Arc::new(ManualClock::new(500));
        let config = RemoteConfig::with_parts(
            Some(Arc::new(RefusingTransport)),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        let error = config.fetch_and_activate().await.unwrap_err();
        assert_eq!(error.code, nsh_firebase_core::error::NETWORK);
        assert_eq!(config.last_fetch_status(), FETCH_FAILURE);
        assert_eq!(config.last_fetch_time_ms(), Some(500));
    }

    #[tokio::test]
    async fn an_invalid_template_records_failure_and_names_itself() {
        let clock = Arc::new(ManualClock::new(500));
        let document = json!({"conditions": [{"name": "dup", "expression": "x"}, {"name": "dup", "expression": "y"}]});
        let config = RemoteConfig::with_parts(
            Some(template_transport(document)),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        let error = config.fetch_and_activate().await.unwrap_err();
        assert_eq!(error.code, crate::codes::INVALID_TEMPLATE);
        assert!(error.message.contains("duplicate"));
        assert_eq!(config.last_fetch_status(), FETCH_FAILURE);
        assert!(config.get("anything").is_none());
    }

    #[test]
    fn the_manual_clock_never_moves_by_itself() {
        let clock = ManualClock::new(1_000);
        clock.advance(4_000);
        assert_eq!(clock.now_ms(), 5_000);
        let config = RemoteConfig::with_parts(None, Arc::new(clock));
        assert_eq!(config.last_fetch_time_ms(), None);
    }

    fn host_with_answers(
        answers: BTreeMap<String, JsonValue>,
    ) -> (NativeRemoteConfig, Arc<RecordingHost>) {
        let host = Arc::new(RecordingHost {
            answers,
            ..RecordingHost::default()
        });
        let native = NativeRemoteConfig::new(Arc::clone(&host) as Arc<dyn FirebaseHost>);
        (native, host)
    }

    #[derive(Default)]
    struct RecordingHost {
        answers: BTreeMap<String, JsonValue>,
        calls: std::sync::Mutex<Vec<(String, JsonValue)>>,
    }

    impl FirebaseHost for RecordingHost {
        fn call(&self, name: &str, args: JsonValue) -> nsh_firebase_core::host::HostCallFuture {
            self.calls
                .lock()
                .expect("recording host lock")
                .push((name.to_owned(), args.clone()));
            let answer = self.answers.get(name).cloned().unwrap_or(JsonValue::Null);
            Box::pin(async move { Ok(answer) })
        }

        fn post(&self, name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            Err(FirebaseError::from_host_code(
                "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
                format!("`{name}` is never posted"),
            ))
        }
    }

    #[tokio::test]
    async fn native_calls_carry_the_contract_wire_shapes() {
        let (native, host) = host_with_answers(BTreeMap::from([
            (NATIVE_SET_DEFAULTS.to_owned(), json!({})),
            (
                NATIVE_GET_DEFAULTS.to_owned(),
                json!({"map": {"k": "host"}}),
            ),
            (
                NATIVE_FETCH_AND_ACTIVATE.to_owned(),
                json!({"activated": true, "lastFetchStatus": "success"}),
            ),
            (NATIVE_GET.to_owned(), json!({"value": "host value"})),
        ]));

        native
            .set_defaults(&json!({"welcome_message": "host defaults", "tip_amount": 5}))
            .await
            .unwrap();
        assert_eq!(native.get_defaults().await.unwrap(), json!({"k": "host"}));
        assert_eq!(
            native.fetch_and_activate().await.unwrap(),
            FetchAndActivateResult {
                activated: true,
                last_fetch_status: "success".to_owned(),
            }
        );
        assert_eq!(
            native.get("welcome_message").await.unwrap().as_deref(),
            Some("host value")
        );
        assert_eq!(native.last_fetch_status(), "success");

        assert_eq!(
            host.calls.lock().expect("recording host lock").clone(),
            vec![
                (
                    NATIVE_SET_DEFAULTS.to_owned(),
                    json!({"map": {"welcome_message": "host defaults", "tip_amount": 5}}),
                ),
                (NATIVE_GET_DEFAULTS.to_owned(), json!({})),
                (NATIVE_FETCH_AND_ACTIVATE.to_owned(), json!({})),
                (NATIVE_GET.to_owned(), json!({"key": "welcome_message"})),
            ]
        );
    }

    #[tokio::test]
    async fn native_typed_reads_coerce_the_wire_value() {
        let (native, _) = host_with_answers(BTreeMap::from([(
            NATIVE_GET.to_owned(),
            json!({"value": "TRUE"}),
        )]));
        assert!(native.get_boolean("anything").await.unwrap());
        assert_eq!(native.get_string("anything").await.unwrap(), "TRUE");
        assert_eq!(native.get_number("anything").await.unwrap(), 0.0);
    }

    #[tokio::test]
    async fn native_validation_refuses_before_any_call() {
        let (native, host) = host_with_answers(BTreeMap::new());
        let error = native.set_defaults(&json!("nope")).await.unwrap_err();
        assert_eq!(error.code, INVALID_ARGUMENT);
        let error = native.get("").await.unwrap_err();
        assert_eq!(error.code, INVALID_ARGUMENT);
        assert!(host.calls.lock().expect("recording host lock").is_empty());
    }

    #[tokio::test]
    async fn a_malformed_native_answer_is_a_host_error() {
        let (native, _) = host_with_answers(BTreeMap::from([
            (NATIVE_GET_DEFAULTS.to_owned(), json!(["not a map"])),
            (NATIVE_GET.to_owned(), json!({"value": 7})),
        ]));
        let error = native.get_defaults().await.unwrap_err();
        assert_eq!(error.code, HOST_ERROR);
        let error = native.get("key").await.unwrap_err();
        assert_eq!(error.code, HOST_ERROR);
    }
}
