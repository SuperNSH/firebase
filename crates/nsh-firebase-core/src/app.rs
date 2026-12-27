use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use crate::{
    bus::EventBus,
    error::{APP_DELETED, DUPLICATE_APP, FirebaseError},
    logging::{LogLevel, log},
    options::{
        EmulatedService, EmulatorEndpoint, EmulatorOptions, FirebaseOptions, FirebaseService,
    },
    subscription::Subscription,
    sync::lock,
    tiered::{configure_installed, post_data_collection, settled_capabilities},
    tokens::{AppCheckTokenRequest, TokenFuture, TokenHub, TokenResult},
    wire::Capabilities,
};

pub const DEFAULT_APP: &str = "[DEFAULT]";
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct FirebaseApp {
    pub name: String,
    pub options: FirebaseOptions,
    pub events: EventBus,
    id: u64,
    emulator: Mutex<EmulatorOptions>,
    data_collection: AtomicBool,
    deleted: AtomicBool,
}

impl std::fmt::Debug for FirebaseApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirebaseApp")
            .field("name", &self.name)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthScheme {
    Bearer,
    Firebase,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestHeaderOptions {
    pub auth: Option<AuthScheme>,
    pub force_refresh: bool,
    pub limited_use_app_check: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseAppConfig {
    pub name: String,
    pub automatic_data_collection_enabled: bool,
}

impl Default for FirebaseAppConfig {
    fn default() -> Self {
        Self {
            name: DEFAULT_APP.to_owned(),
            automatic_data_collection_enabled: true,
        }
    }
}

#[derive(Default)]
struct EngineState {
    tokens: Rc<TokenHub>,
    disposers: Vec<(u64, Box<dyn FnOnce()>)>,
    next_disposer: u64,
}

thread_local! {
    static ENGINE: RefCell<HashMap<u64, EngineState>> = RefCell::new(HashMap::new());
}

static APPS: OnceLock<Mutex<Vec<Arc<FirebaseApp>>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn registry() -> &'static Mutex<Vec<Arc<FirebaseApp>>> {
    APPS.get_or_init(|| Mutex::new(Vec::new()))
}

impl FirebaseApp {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted.load(Ordering::SeqCst)
    }

    pub fn automatic_data_collection_enabled(&self) -> bool {
        self.data_collection.load(Ordering::SeqCst)
    }

    pub fn set_automatic_data_collection_enabled(&self, enabled: bool) {
        self.data_collection.store(enabled, Ordering::SeqCst);
        post_data_collection(self);
    }

    pub fn connect_emulator(&self, service: EmulatedService, endpoint: EmulatorEndpoint) {
        lock(&self.emulator).connect(service, endpoint);
    }

    pub fn service_url(&self, service: FirebaseService, region: &str) -> String {
        let options = FirebaseOptions {
            emulator: lock(&self.emulator).clone(),
            ..self.options.clone()
        };
        options.service_url(service, region)
    }

    pub fn set_auth_token_provider(&self, provider: impl Fn(bool) -> TokenFuture + 'static) {
        self.tokens().set_auth_provider(Some(Rc::new(provider)));
    }

    pub fn clear_auth_token_provider(&self) {
        self.tokens().set_auth_provider(None);
    }

    pub fn set_app_check_token_provider(
        &self,
        provider: impl Fn(AppCheckTokenRequest) -> TokenFuture + 'static,
    ) {
        self.tokens()
            .set_app_check_provider(Some(Rc::new(provider)));
    }

    pub fn clear_app_check_token_provider(&self) {
        self.tokens().set_app_check_provider(None);
    }

    pub async fn auth_token(&self, force_refresh: bool) -> TokenResult {
        self.assert_active()?;
        self.tokens().auth_token(force_refresh).await
    }

    pub async fn app_check_token(&self, request: AppCheckTokenRequest) -> TokenResult {
        self.assert_active()?;
        self.tokens().app_check_token(request).await
    }

    pub fn on_auth_token_changed(&self, listener: impl Fn(Option<&str>) + 'static) -> Subscription {
        self.tokens().on_auth_token_changed(Rc::new(listener))
    }

    pub fn notify_auth_token_changed(&self, token: Option<&str>) {
        self.tokens().auth_token_changed(token);
    }

    pub fn announced_auth_token(&self) -> Option<Option<String>> {
        self.tokens().announced()
    }

    pub async fn request_headers(
        &self,
        options: RequestHeaderOptions,
    ) -> Result<Vec<(String, String)>, FirebaseError> {
        self.assert_active()?;
        let mut headers = restricted_key_headers(settled_capabilities().await);
        if cfg!(not(target_arch = "wasm32")) {
            headers.push((
                "X-Goog-Api-Client".to_owned(),
                format!("gl-nsh/ fire/{SDK_VERSION}"),
            ));
        }
        let request = AppCheckTokenRequest {
            limited_use: options.limited_use_app_check,
            ..AppCheckTokenRequest::default()
        };
        match self.tokens().app_check_token(request).await {
            Ok(Some(token)) => headers.push(("X-Firebase-AppCheck".to_owned(), token)),
            Ok(None) => {}
            Err(_) => log(
                LogLevel::Warn,
                "firebase",
                "the App Check token provider failed; the request goes without a token",
            ),
        }
        if let Some(scheme) = options.auth
            && let Some(token) = self.tokens().auth_token(options.force_refresh).await?
        {
            let scheme = match scheme {
                AuthScheme::Bearer => "Bearer",
                AuthScheme::Firebase => "Firebase",
            };
            headers.push(("Authorization".to_owned(), format!("{scheme} {token}")));
        }
        Ok(headers)
    }

    pub fn on_delete(&self, dispose: impl FnOnce() + 'static) -> Subscription {
        let app = self.id;
        let id = ENGINE.with_borrow_mut(|engine| {
            let state = engine.entry(app).or_default();
            state.next_disposer += 1;
            state
                .disposers
                .push((state.next_disposer, Box::new(dispose)));
            state.next_disposer
        });
        Subscription::new(move || {
            let removed = ENGINE.try_with(|engine| {
                let mut engine = engine.borrow_mut();
                let state = engine.get_mut(&app)?;
                let index = state.disposers.iter().position(|(known, _)| *known == id)?;
                Some(state.disposers.remove(index))
            });
            drop(removed);
        })
    }

    fn assert_active(&self) -> Result<(), FirebaseError> {
        if self.is_deleted() {
            return Err(FirebaseError::new(
                APP_DELETED,
                format!("the app `{}` was deleted", self.name),
            ));
        }
        Ok(())
    }

    fn tokens(&self) -> Rc<TokenHub> {
        ENGINE.with_borrow_mut(|engine| Rc::clone(&engine.entry(self.id).or_default().tokens))
    }
}

fn restricted_key_headers(capabilities: Option<Capabilities>) -> Vec<(String, String)> {
    let Some(capabilities) = capabilities else {
        return Vec::new();
    };
    let Some(application_id) = capabilities.application_id else {
        return Vec::new();
    };
    match capabilities.platform.as_str() {
        "android" => {
            let mut headers = vec![("X-Android-Package".to_owned(), application_id)];
            if let Some(certificate) = capabilities.signing_sha1 {
                headers.push(("X-Android-Cert".to_owned(), certificate));
            }
            headers
        }
        "web" => Vec::new(),
        _ => vec![("X-Ios-Bundle-Identifier".to_owned(), application_id)],
    }
}

pub fn initialize_app(
    options: FirebaseOptions,
    name: &str,
) -> Result<Arc<FirebaseApp>, FirebaseError> {
    initialize_app_with(
        options,
        FirebaseAppConfig {
            name: name.to_owned(),
            ..FirebaseAppConfig::default()
        },
    )
}

pub fn initialize_app_with(
    options: FirebaseOptions,
    config: FirebaseAppConfig,
) -> Result<Arc<FirebaseApp>, FirebaseError> {
    options.validate()?;
    let name = config.name;
    let mut apps = lock(registry());
    if let Some(existing) = apps.iter().find(|app| app.name == name) {
        if existing.options == options {
            return Ok(Arc::clone(existing));
        }
        return Err(FirebaseError::new(
            DUPLICATE_APP,
            format!("the app `{name}` already exists with other options"),
        ));
    }
    let app = Arc::new(FirebaseApp {
        name,
        emulator: Mutex::new(options.emulator.clone()),
        options,
        events: EventBus::new(),
        id: NEXT_ID.fetch_add(1, Ordering::SeqCst),
        data_collection: AtomicBool::new(config.automatic_data_collection_enabled),
        deleted: AtomicBool::new(false),
    });
    apps.push(Arc::clone(&app));
    drop(apps);
    configure_installed();
    Ok(app)
}

pub fn get_app(name: &str) -> Result<Arc<FirebaseApp>, FirebaseError> {
    let apps = lock(registry());
    apps.iter()
        .find(|app| app.name == name)
        .map(Arc::clone)
        .ok_or_else(|| {
            FirebaseError::new(
                crate::error::NO_APP,
                format!("no app named `{name}`; call initialize_app first"),
            )
        })
}

pub fn get_apps() -> Vec<Arc<FirebaseApp>> {
    lock(registry()).clone()
}

pub fn delete_app(app: &Arc<FirebaseApp>) {
    lock(registry()).retain(|known| !Arc::ptr_eq(known, app));
    app.deleted.store(true, Ordering::SeqCst);
    let state = ENGINE.with_borrow_mut(|engine| engine.remove(&app.id));
    if let Some(state) = state {
        for (_, dispose) in state.disposers {
            dispose();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    use futures_util::FutureExt;

    #[test]
    fn initializing_twice_returns_one_app() {
        let first = initialize_app(FirebaseOptions::demo(), "once-test").unwrap();
        let second = initialize_app(FirebaseOptions::demo(), "once-test").unwrap();
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn one_name_with_other_options_is_a_duplicate() {
        initialize_app(FirebaseOptions::demo(), "duplicate-test").unwrap();
        let mut other = FirebaseOptions::demo();
        other.app_id = "1:111111111111:web:other".to_owned();
        let error = initialize_app(other, "duplicate-test").unwrap_err();
        assert_eq!(error.code, "core/duplicate-app");
    }

    #[test]
    fn an_app_can_start_without_data_collection() {
        let config = FirebaseAppConfig {
            name: "collection-test".to_owned(),
            automatic_data_collection_enabled: false,
        };
        let app = initialize_app_with(FirebaseOptions::demo(), config).unwrap();
        assert_eq!(app.name, "collection-test");
        assert!(!app.automatic_data_collection_enabled());
        assert!(FirebaseAppConfig::default().automatic_data_collection_enabled);
    }

    #[test]
    fn a_missing_app_is_a_stable_no_app_error() {
        let error = get_app("never-initialized-test").unwrap_err();
        assert_eq!(error.code, crate::error::NO_APP);
    }

    #[test]
    fn invalid_options_never_reach_the_registry() {
        let error = initialize_app(FirebaseOptions::default(), "invalid-test").unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert!(get_app("invalid-test").is_err());
    }

    #[test]
    fn debug_output_of_an_app_never_holds_the_api_key() {
        let app = initialize_app(FirebaseOptions::demo(), "debug-test").unwrap();
        assert!(!format!("{app:?}").contains("demo-nsh-fake-api-key"));
    }

    #[tokio::test]
    async fn deleting_an_app_disposes_its_services_and_frees_its_name() {
        let app = initialize_app(FirebaseOptions::demo(), "delete-test").unwrap();
        let disposed = Rc::new(Cell::new(0));
        let (kept, dropped) = (Rc::clone(&disposed), Rc::clone(&disposed));
        let _kept = app.on_delete(move || kept.set(kept.get() + 1));
        drop(app.on_delete(move || dropped.set(dropped.get() + 10)));
        delete_app(&app);
        assert_eq!(disposed.get(), 1);
        assert!(get_app("delete-test").is_err());
        assert_eq!(
            app.auth_token(false).await.unwrap_err().code,
            "core/app-deleted"
        );
        let again = initialize_app(FirebaseOptions::demo(), "delete-test").unwrap();
        assert!(!Arc::ptr_eq(&app, &again));
    }

    #[tokio::test]
    async fn request_headers_carry_the_tokens_of_the_hub() {
        let app = initialize_app(FirebaseOptions::demo(), "headers-test").unwrap();
        app.set_auth_token_provider(|_| async { Ok(Some("id-token".to_owned())) }.boxed_local());
        app.set_app_check_token_provider(|_| {
            async { Ok(Some("check-token".to_owned())) }.boxed_local()
        });
        let headers = app
            .request_headers(RequestHeaderOptions {
                auth: Some(AuthScheme::Firebase),
                ..RequestHeaderOptions::default()
            })
            .await
            .unwrap();
        let header = |name: &str| {
            headers
                .iter()
                .find(|(known, _)| known == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(header("Authorization"), Some("Firebase id-token"));
        assert_eq!(header("X-Firebase-AppCheck"), Some("check-token"));
    }

    #[tokio::test]
    async fn a_failing_app_check_provider_never_stops_a_request() {
        let app = initialize_app(FirebaseOptions::demo(), "check-fails-test").unwrap();
        app.set_app_check_token_provider(|_| {
            async { Err(FirebaseError::new("app-check/token-error", "no")) }.boxed_local()
        });
        let headers = app
            .request_headers(RequestHeaderOptions::default())
            .await
            .unwrap();
        assert!(
            headers
                .iter()
                .all(|(name, _)| name != "X-Firebase-AppCheck")
        );
    }

    #[test]
    fn an_emulator_connected_later_moves_its_service_only() {
        let app = initialize_app(FirebaseOptions::demo(), "emulator-test").unwrap();
        app.connect_emulator(EmulatedService::Firestore, EmulatorEndpoint::new(18_080));
        assert_eq!(
            app.service_url(FirebaseService::Firestore, "us-central1"),
            "http://127.0.0.1:18080"
        );
        assert_eq!(
            app.service_url(FirebaseService::DataConnect, "us-central1"),
            "https://firebasedataconnect.googleapis.com"
        );
    }
}
