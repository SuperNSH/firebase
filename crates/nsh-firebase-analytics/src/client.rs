use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nsh_core::{
    platform::Lifecycle,
    prelude::{Owner, effect, lifecycle, spawn, timer, try_os},
};
use nsh_firebase_core::{FirebaseApp, FirebaseError, app::DEFAULT_APP, lock};
use serde_json::{Map, Value as JsonValue};

use crate::{
    clock::{Clock, SystemClock},
    model::{AnalyticsConfig, AnalyticsEvent, Consent, ConsentStatus},
    queue::{Action, QueueState},
    storage::{CLIENT_ID_KEY, EngineStorage, KeyValueStorage, ensure_client_id, random_client_id},
    transport::{CollectorTransport, InMemoryTransport, MeasurementProtocolTransport, Transport},
    validate::{validate_event_name, validate_params, validate_user_property},
};

const STATE_KEY: &str = "nsh.firebase.analytics.state";

fn state_key(app: &FirebaseApp) -> String {
    if app.name == DEFAULT_APP {
        STATE_KEY.to_owned()
    } else {
        format!("{STATE_KEY}.{}", app.name)
    }
}

thread_local! {
    static ENGINE_CLIENTS: RefCell<BTreeMap<String, Weak<Shared>>> =
        const { RefCell::new(BTreeMap::new()) };
}

struct SendingGuard<'a>(&'a AtomicBool);

impl Drop for SendingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct Shared {
    app: Arc<FirebaseApp>,
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    storage: Arc<dyn KeyValueStorage>,
    state: Mutex<QueueState>,
    sending: AtomicBool,
    waiting: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        lock(&self.state)
    }

    fn save(&self) {
        let saved = self.lock().saved();
        if let Ok(text) = serde_json::to_string(&saved) {
            self.storage.set(&state_key(&self.app), &text);
        }
    }

    fn change<R>(&self, change: impl FnOnce(&mut QueueState) -> R) -> R {
        let result = change(&mut self.lock());
        self.save();
        result
    }

    fn wait(&self) -> Option<Duration> {
        let state = self.lock();
        if state.pending() == 0 || state.blocked() || self.app.is_deleted() {
            self.waiting.store(false, Ordering::SeqCst);
            return None;
        }
        let ms = state.next_send_at_ms.saturating_sub(self.clock.now_ms());
        Some(Duration::from_millis(ms.max(1)))
    }

    async fn poll(&self, now_ms: u64, force: bool) -> Result<(), FirebaseError> {
        if self.sending.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let _guard = SendingGuard(&self.sending);
        loop {
            let action = self.lock().take_action(now_ms, force);
            let Action::Send { batch } = action else {
                return Ok(());
            };
            let result = self.transport.send(&batch).await;
            self.change(|state| match &result {
                Ok(()) => state.record_success(now_ms),
                Err(_) => state.record_failure(now_ms),
            });
            result?;
            if !force {
                return Ok(());
            }
        }
    }
}

#[derive(Clone)]
pub struct Analytics {
    shared: Arc<Shared>,
    prefers_native: bool,
}

impl Analytics {
    pub fn new(
        app: &Arc<FirebaseApp>,
        transport: Arc<dyn Transport>,
        config: AnalyticsConfig,
    ) -> Result<Self, FirebaseError> {
        let key = state_key(app);
        let holds_events = ENGINE_CLIENTS.with_borrow(|clients| {
            clients
                .get(&key)
                .is_some_and(|client| client.strong_count() > 0)
        });
        let client = Self::build(
            app,
            transport,
            Arc::new(SystemClock),
            Arc::new(EngineStorage),
            config,
            !holds_events,
        )?;
        ENGINE_CLIENTS.with_borrow_mut(|clients| {
            clients.insert(key, Arc::downgrade(&client.shared));
        });
        Ok(client)
    }

    pub fn with_parts(
        app: &Arc<FirebaseApp>,
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn KeyValueStorage>,
        config: AnalyticsConfig,
    ) -> Result<Self, FirebaseError> {
        Self::build(app, transport, clock, storage, config, true)
    }

    fn build(
        app: &Arc<FirebaseApp>,
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn KeyValueStorage>,
        config: AnalyticsConfig,
        restores_events: bool,
    ) -> Result<Self, FirebaseError> {
        config.validate()?;
        let client_id = ensure_client_id(storage.as_ref());
        let next_send_at = clock.now_ms().saturating_add(config.flush_interval_ms);
        let mut state = QueueState::new(config, next_send_at);
        state.client_id = client_id;
        state.collects_by_default = app.automatic_data_collection_enabled();
        let saved = storage.get(&state_key(app));
        if let Some(saved) = saved.and_then(|text| serde_json::from_str(&text).ok()) {
            state.restore(saved, restores_events);
        }
        let analytics = Self {
            shared: Arc::new(Shared {
                app: Arc::clone(app),
                transport,
                clock,
                storage,
                state: Mutex::new(state),
                sending: AtomicBool::new(false),
                waiting: AtomicBool::new(false),
            }),
            prefers_native: false,
        };
        analytics.follow_lifecycle();
        analytics.schedule();
        Ok(analytics)
    }

    pub fn with_collector(
        app: &Arc<FirebaseApp>,
        endpoint: impl Into<String>,
        config: AnalyticsConfig,
    ) -> Result<Self, FirebaseError> {
        Self::new(app, Arc::new(CollectorTransport::new(endpoint)), config)
    }

    pub fn with_measurement_protocol(
        app: &Arc<FirebaseApp>,
        base_url: impl Into<String>,
        api_secret: impl Into<String>,
        measurement_id: impl Into<String>,
        config: AnalyticsConfig,
    ) -> Result<Self, FirebaseError> {
        let prefers_native = !config.force_pure;
        let transport = MeasurementProtocolTransport::new(base_url, api_secret, measurement_id);
        Ok(Self {
            prefers_native,
            ..Self::new(app, Arc::new(transport), config)?
        })
    }

    pub(crate) fn prefers_native(&self) -> bool {
        self.prefers_native
    }

    pub fn recording(
        app: &Arc<FirebaseApp>,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn KeyValueStorage>,
        config: AnalyticsConfig,
    ) -> Result<(Self, Arc<InMemoryTransport>), FirebaseError> {
        let transport = Arc::new(InMemoryTransport::new());
        let client = Self::with_parts(
            app,
            Arc::clone(&transport) as Arc<dyn Transport>,
            clock,
            storage,
            config,
        )?;
        Ok((client, transport))
    }

    pub fn log_event(&self, name: &str, params: Option<JsonValue>) -> Result<(), FirebaseError> {
        validate_event_name(name)?;
        validate_params(params.as_ref())?;
        let now_ms = self.shared.clock.now_ms();
        let params = params.unwrap_or_else(|| JsonValue::Object(Map::new()));
        let event = AnalyticsEvent::new(name, params, now_ms);
        let full = self.shared.change(|state| {
            state.push(event, now_ms);
            state.full()
        });
        if full && try_os().is_some() {
            let shared = Arc::clone(&self.shared);
            Owner::detached().run(|| {
                spawn(async move {
                    let _ = shared.poll(now_ms, false).await;
                })
            });
        }
        self.schedule();
        Ok(())
    }

    pub fn log_screen_view(
        &self,
        screen_name: &str,
        screen_class: Option<&str>,
    ) -> Result<(), FirebaseError> {
        self.log_screen_view_with(screen_name, screen_class, None)
    }

    pub(crate) fn log_screen_view_with(
        &self,
        screen_name: &str,
        screen_class: Option<&str>,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_params(params.as_ref())?;
        let mut params = params.unwrap_or_else(|| JsonValue::Object(Map::new()));
        params["screen_name"] = JsonValue::from(screen_name);
        if let Some(class) = screen_class {
            params["screen_class"] = JsonValue::from(class);
        }
        self.log_event("screen_view", Some(params))
    }

    pub fn set_user_property(&self, key: &str, value: JsonValue) -> Result<(), FirebaseError> {
        validate_user_property(key, &value)?;
        self.shared
            .change(|state| state.set_user_property(key, value));
        Ok(())
    }

    pub fn set_user_id(&self, user_id: Option<&str>) {
        self.shared.change(|state| state.set_user_id(user_id));
    }

    pub fn set_consent(&self, consent: Consent) {
        self.shared.change(|state| state.set_consent(consent));
        self.schedule();
    }

    pub fn set_debug_view_enabled(&self, enabled: bool) {
        self.shared.lock().debug = enabled;
    }

    pub fn set_analytics_collection_enabled(&self, enabled: bool) {
        self.shared
            .change(|state| state.collection_enabled = Some(enabled));
        self.schedule();
    }

    pub fn set_session_timeout_duration(&self, ms: u64) {
        self.shared.lock().session.timeout_ms = ms;
    }

    pub fn reset_analytics_data(&self) {
        let client_id = random_client_id();
        self.shared.storage.set(CLIENT_ID_KEY, &client_id);
        let now_ms = self.shared.clock.now_ms();
        self.shared.change(|state| state.reset(client_id, now_ms));
    }

    pub fn set_default_event_parameters(
        &self,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_params(params.as_ref())?;
        let params = params.and_then(|params| params.as_object().cloned());
        self.shared
            .change(|state| state.default_params = params.unwrap_or_default());
        Ok(())
    }

    pub fn get_app_instance_id(&self) -> Option<String> {
        let state = self.shared.lock();
        let denied = state.consent.analytics_storage == ConsentStatus::Denied;
        (!denied).then(|| state.client_id.clone())
    }

    pub fn get_session_id(&self) -> Option<i64> {
        let now_ms = self.shared.clock.now_ms();
        self.shared.lock().session.id(now_ms)
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.shared.app
    }

    pub fn client_id(&self) -> String {
        self.shared.lock().client_id.clone()
    }

    pub fn pending(&self) -> usize {
        self.shared.lock().pending()
    }

    pub fn dropped(&self) -> u64 {
        self.shared.lock().dropped_events
    }

    pub fn next_send_at_ms(&self) -> u64 {
        self.shared.lock().next_send_at_ms
    }

    pub async fn poll(&self, now_ms: u64) -> Result<(), FirebaseError> {
        self.shared.poll(now_ms, false).await
    }

    pub async fn flush(&self) -> Result<(), FirebaseError> {
        self.shared.poll(self.shared.clock.now_ms(), true).await
    }

    fn schedule(&self) {
        let shared = &self.shared;
        if try_os().is_none() || shared.waiting.swap(true, Ordering::SeqCst) {
            return;
        }
        let shared = Arc::downgrade(shared);
        // why: NSH cancels a task with its component, and the queue outlives the screen that logged.
        Owner::detached().run(|| spawn(send_when_due(shared)));
    }

    fn follow_lifecycle(&self) {
        if try_os().is_none() {
            return;
        }
        let shared = Arc::downgrade(&self.shared);
        Owner::detached().run(|| {
            effect(move || {
                let background = lifecycle() == Lifecycle::Background;
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let now_ms = shared.clock.now_ms();
                if !background {
                    shared.lock().session.foreground(now_ms);
                    return;
                }
                shared.lock().session.background(now_ms);
                Owner::detached().run(|| {
                    spawn(async move {
                        let _ = shared.poll(now_ms, true).await;
                    })
                });
            });
        });
    }
}

async fn send_when_due(shared: Weak<Shared>) {
    while let Some(delay) = shared.upgrade().and_then(|shared| shared.wait()) {
        timer(delay).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let now_ms = shared.clock.now_ms();
        let _ = shared.poll(now_ms, false).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::model::ConsentStatus;
    use crate::storage::MemoryStorage;
    use nsh_firebase_core::error::NETWORK;
    use serde_json::json;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::AtomicU32;
    use std::sync::atomic::Ordering::SeqCst;

    fn app() -> Arc<FirebaseApp> {
        nsh_firebase_core::initialize_app(
            nsh_firebase_core::FirebaseOptions::demo(),
            "analytics-client-test",
        )
        .unwrap()
    }

    struct FlakyTransport {
        failures: AtomicU32,
    }

    impl Transport for FlakyTransport {
        fn send<'a>(
            &'a self,
            _batch: &'a crate::model::Batch,
        ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
            let mut current = self.failures.load(SeqCst);
            let will_fail = loop {
                if current == 0 {
                    break false;
                }
                match self
                    .failures
                    .compare_exchange(current, current - 1, SeqCst, SeqCst)
                {
                    Ok(_) => break true,
                    Err(actual) => current = actual,
                }
            };
            Box::pin(async move {
                if will_fail {
                    Err(FirebaseError::new(NETWORK, "transport down"))
                } else {
                    Ok(())
                }
            })
        }
    }

    #[tokio::test]
    async fn interval_flush_is_clock_driven() {
        let clock = Arc::new(ManualClock::new(0));
        let (client, transport) = Analytics::recording(
            &app(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::new(MemoryStorage::new()),
            AnalyticsConfig::default(),
        )
        .unwrap();
        client
            .log_event("level_up", Some(json!({"level": 2})))
            .unwrap();
        client.poll(clock.now_ms()).await.unwrap();
        assert_eq!(transport.batches().len(), 0, "the interval has not elapsed");
        clock.advance(10_000);
        client.poll(clock.now_ms()).await.unwrap();
        let batches = transport.batches();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].events[0].name, "level_up");
    }

    #[tokio::test]
    async fn consent_denied_blocks_the_transport_and_regrant_resumes() {
        let clock = Arc::new(ManualClock::new(0));
        let (client, transport) = Analytics::recording(
            &app(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::new(MemoryStorage::new()),
            AnalyticsConfig::default(),
        )
        .unwrap();
        client.log_event("level_up", None).unwrap();
        client.set_consent(Consent {
            analytics_storage: ConsentStatus::Denied,
            ..Consent::default()
        });
        clock.advance(60_000);
        client.poll(clock.now_ms()).await.unwrap();
        client.flush().await.unwrap();
        assert!(
            transport.batches().is_empty(),
            "denied consent must stop sends"
        );
        client.set_consent(Consent::default());
        client.poll(clock.now_ms()).await.unwrap();
        assert_eq!(transport.batches().len(), 1);
    }

    #[tokio::test]
    async fn retry_then_success_after_backoff() {
        let clock = Arc::new(ManualClock::new(0));
        let transport = Arc::new(FlakyTransport {
            failures: AtomicU32::new(1),
        });
        let client = Analytics::with_parts(
            &app(),
            Arc::clone(&transport) as Arc<dyn Transport>,
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::new(MemoryStorage::new()),
            AnalyticsConfig::default(),
        )
        .unwrap();
        client.log_event("level_up", None).unwrap();
        clock.advance(10_000);
        let error = client.poll(clock.now_ms()).await.unwrap_err();
        assert_eq!(error.code, NETWORK);
        clock.advance(500);
        client.poll(clock.now_ms()).await.unwrap();
        assert_eq!(client.pending(), 1, "the batch waits out its backoff");
        clock.advance(500);
        client.poll(clock.now_ms()).await.unwrap();
        assert_eq!(client.pending(), 0, "the retry landed");
    }

    #[tokio::test]
    async fn screen_views_and_user_data_shape_the_batch() {
        let clock = Arc::new(ManualClock::new(0));
        let (client, transport) = Analytics::recording(
            &app(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::new(MemoryStorage::new()),
            AnalyticsConfig::default(),
        )
        .unwrap();
        client.set_user_id(Some("user-7"));
        client
            .set_user_property("difficulty", json!("hard"))
            .unwrap();
        client
            .log_screen_view("Settings", Some("SettingsScreen"))
            .unwrap();
        client.flush().await.unwrap();
        let batches = transport.batches();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].user_id.as_deref(), Some("user-7"));
        assert_eq!(
            batches[0].user_properties,
            json!({"difficulty": {"value": "hard"}})
        );
        assert_eq!(batches[0].events[0].name, "screen_view");
        assert_eq!(
            batches[0].events[0].params,
            json!({"screen_name": "Settings", "screen_class": "SettingsScreen"})
        );
    }

    #[tokio::test]
    async fn the_client_id_survives_a_new_client_over_one_storage() {
        let storage = Arc::new(MemoryStorage::new());
        let clock = Arc::new(ManualClock::new(0));
        let (first, _) = Analytics::recording(
            &app(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::clone(&storage) as Arc<dyn KeyValueStorage>,
            AnalyticsConfig::default(),
        )
        .unwrap();
        let (second, _) = Analytics::recording(
            &app(),
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::clone(&storage) as Arc<dyn KeyValueStorage>,
            AnalyticsConfig::default(),
        )
        .unwrap();
        assert_eq!(first.client_id(), second.client_id());
    }
}
