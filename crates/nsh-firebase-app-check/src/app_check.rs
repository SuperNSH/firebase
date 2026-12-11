use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::future::FutureExt;
use nsh_core::prelude::{Owner, spawn, timer, try_os};
use nsh_firebase_core::{
    AppCheckTokenRequest, FirebaseApp, FirebaseError, FirebaseHost, LogLevel, Subscription,
    WireCall, call, call_or, default_host, error::APP_DELETED, is_native_supported, logging::log,
    wire_gen as contract,
};
use serde_json::{Value as JsonValue, json};

use crate::clock::{Clock, SystemClock};
use crate::error::{
    THROTTLED, empty_debug_token, invalid_argument, invalid_response, needs_attestation,
    not_activated, provider_failure, reply_error, unavailable,
};
use crate::local::{
    Activation, Choice, Flight, Listening, Local, Route, Throttle, TokenResult, forget, local,
    within,
};
use crate::provider::{AppCheckProvider, resolve};
use crate::refresh::{refresh_delay, retry_delay, throttle_delay};
use crate::store::{CachedToken, EngineStore, KeyValueStore, store_key};
use crate::sync::lock;
use crate::transport::{Exchange, FetchExchange};
use crate::wire::{Claim, exchange_request, parse_token_reply};

pub const NATIVE_GET_TOKEN: &str = "firebase.appCheck.getToken";

const TOKEN_CHANGED: &str = "firebase.appCheck.tokenChanged";
const RECAPTCHA_ACTION: &str = "fire_app_check";
const DEFAULT_APP: &str = "[DEFAULT]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCheckToken {
    pub token: String,
    pub expires_at_ms: Option<u64>,
}

impl From<CachedToken> for AppCheckToken {
    fn from(cached: CachedToken) -> Self {
        Self {
            token: cached.token,
            expires_at_ms: Some(cached.expires_at_ms),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppCheckOptions {
    pub debug_token: String,
    pub base_url: String,
}

impl AppCheckOptions {
    pub fn debug(debug_token: impl Into<String>) -> Self {
        Self {
            debug_token: debug_token.into(),
            base_url: crate::wire::APP_CHECK_BASE.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GetTokenOptions {
    pub debug: bool,
    pub force_refresh: bool,
}

#[derive(Clone)]
pub struct AppCheck {
    inner: Arc<Inner>,
}

struct Inner {
    id: u64,
    app: Arc<FirebaseApp>,
    exchange: Arc<dyn Exchange>,
    clock: Arc<dyn Clock>,
    store: Arc<dyn KeyValueStore>,
    options: AppCheckOptions,
    cache: Mutex<Option<CachedToken>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        forget(self.id);
    }
}

impl std::fmt::Debug for AppCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppCheck")
            .field("app", &self.inner.app.name)
            .finish_non_exhaustive()
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static SHARED: RefCell<Vec<AppCheck>> = const { RefCell::new(Vec::new()) };
}

pub fn get_app_check(app: &Arc<FirebaseApp>) -> AppCheck {
    if let Some(client) = shared_for(app) {
        return client;
    }
    let client = AppCheck::new(app, Arc::new(EngineStore), AppCheckOptions::debug(""));
    client.share_with_app();
    client
}

pub fn initialize_app_check(
    app: &Arc<FirebaseApp>,
    provider: &AppCheckProvider,
    token_auto_refresh_enabled: Option<bool>,
) -> Result<AppCheck, FirebaseError> {
    let client = get_app_check(app);
    client.begin(provider, token_auto_refresh_enabled)?;
    if try_os().is_some() {
        let starting = client.clone();
        Owner::detached().run(|| {
            spawn(async move {
                if let Err(error) = starting.start().await {
                    let message = format!("App Check is not active: {}", error.code);
                    log(LogLevel::Warn, "app-check", &message);
                }
            })
        });
    }
    Ok(client)
}

fn shared_for(app: &Arc<FirebaseApp>) -> Option<AppCheck> {
    SHARED.with_borrow(|shared| {
        shared
            .iter()
            .find(|client| Arc::ptr_eq(&client.inner.app, app))
            .cloned()
    })
}

impl AppCheck {
    pub fn new(
        app: &Arc<FirebaseApp>,
        store: Arc<dyn KeyValueStore>,
        options: AppCheckOptions,
    ) -> Self {
        Self::with_parts(
            app,
            Arc::new(FetchExchange),
            Arc::new(SystemClock),
            store,
            options,
        )
    }

    pub fn with_parts(
        app: &Arc<FirebaseApp>,
        exchange: Arc<dyn Exchange>,
        clock: Arc<dyn Clock>,
        store: Arc<dyn KeyValueStore>,
        options: AppCheckOptions,
    ) -> Self {
        let client = Self {
            inner: Arc::new(Inner {
                id: NEXT_ID.fetch_add(1, Ordering::SeqCst),
                app: Arc::clone(app),
                exchange,
                clock,
                store,
                options,
                cache: Mutex::new(None),
            }),
        };
        client.restore();
        client
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.inner.app
    }

    pub fn restore(&self) {
        let cached = self
            .inner
            .store
            .get(&self.store_key())
            .as_deref()
            .and_then(CachedToken::decode);
        *lock(&self.inner.cache) = cached;
        let valid = self.valid_token();
        self.local().borrow_mut().latest = valid.clone().map(AppCheckToken::from);
        *lock(&self.inner.cache) = valid;
    }

    pub async fn activate(
        &self,
        provider: &AppCheckProvider,
        token_auto_refresh_enabled: Option<bool>,
    ) -> Result<(), FirebaseError> {
        self.begin(provider, token_auto_refresh_enabled)?;
        self.start().await
    }

    pub async fn get_token(&self, debug: bool) -> Result<AppCheckToken, FirebaseError> {
        self.get_token_with(GetTokenOptions {
            debug,
            ..GetTokenOptions::default()
        })
        .await
    }

    pub async fn get_token_with(
        &self,
        options: GetTokenOptions,
    ) -> Result<AppCheckToken, FirebaseError> {
        self.check_active()?;
        if options.debug || self.generation().is_none() {
            return self.without_activation(options).await;
        }
        match self.route().await? {
            Route::Pure => self.pure_token(self.source()?, options.force_refresh).await,
            Route::Native => {
                let client = self.clone();
                let args = contract::AppCheckGetTokenArgs {
                    app: self.app_arg(),
                    force_refresh: options.force_refresh.then_some(true),
                    ..contract::AppCheckGetTokenArgs::default()
                };
                self.share(options.force_refresh, async move {
                    client.native_token(args).await
                })
                .await
            }
        }
    }

    pub async fn get_limited_use_token(&self) -> Result<AppCheckToken, FirebaseError> {
        self.check_active()?;
        if self.generation().is_none() {
            return Err(not_activated());
        }
        match self.route().await? {
            Route::Pure => Ok(self.mint(&self.source()?, true).await?.into()),
            Route::Native => {
                self.native_token(contract::AppCheckGetTokenArgs {
                    app: self.app_arg(),
                    limited_use: Some(true),
                    ..contract::AppCheckGetTokenArgs::default()
                })
                .await
            }
        }
    }

    pub async fn set_token_auto_refresh_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        self.check_active()?;
        self.local().borrow_mut().auto_refresh = Some(enabled);
        if self.generation().is_some() && self.route().await? == Route::Pure {
            self.schedule();
            return Ok(());
        }
        let args = contract::AppCheckSetAutoRefreshArgs {
            app: self.app_arg(),
            enabled,
        };
        call_or::<contract::AppCheckSetAutoRefresh, _>(&args, || async { Ok(contract::Empty {}) })
            .await
            .map(drop)
    }

    pub fn on_token_changed(
        &self,
        listener: impl Fn(Result<&AppCheckToken, &FirebaseError>) + 'static,
    ) -> Subscription {
        self.dispose_with_app();
        let local = self.local();
        let id = local.borrow_mut().next();
        local.borrow_mut().listeners.push(Listening {
            id,
            heard: None,
            listener: Rc::new(listener),
        });
        if try_os().is_some() {
            let client = Arc::downgrade(&self.inner);
            Owner::detached().run(|| {
                spawn(async move {
                    if let Some(inner) = client.upgrade() {
                        Self { inner }.replay(id);
                    }
                })
            });
        }
        if local.borrow().events.is_none() {
            let client = Arc::downgrade(&self.inner);
            let events = default_host().on(
                TOKEN_CHANGED,
                Rc::new(move |payload: &JsonValue| {
                    if let Some(inner) = client.upgrade() {
                        Self { inner }.native_changed(payload);
                    }
                }),
            );
            local.borrow_mut().events = Some(events);
        }
        Subscription::new(move || {
            let mut state = local.borrow_mut();
            let index = state.listeners.iter().position(|one| one.id == id);
            let removed = index.map(|index| state.listeners.remove(index));
            let events = if state.listeners.is_empty() {
                state.events.take()
            } else {
                None
            };
            drop(state);
            drop((removed, events));
        })
    }

    fn begin(
        &self,
        provider: &AppCheckProvider,
        auto_refresh: Option<bool>,
    ) -> Result<(), FirebaseError> {
        self.check_active()?;
        let source = resolve(provider);
        if let Some(
            AppCheckProvider::ReCaptchaV3 { site_key }
            | AppCheckProvider::ReCaptchaEnterprise { site_key },
        ) = &source
            && site_key.is_empty()
        {
            return Err(invalid_argument("a reCAPTCHA provider needs a site key"));
        }
        self.share_with_app();
        let local = self.local();
        let replaced = {
            let mut state = local.borrow_mut();
            let auto_refresh = auto_refresh
                .or(state.auto_refresh)
                .unwrap_or_else(|| self.inner.app.automatic_data_collection_enabled());
            state.auto_refresh = Some(auto_refresh);
            state.throttle = None;
            state.failures = 0;
            let activation = Activation {
                generation: state.next(),
                source,
                route: None,
            };
            (state.activation.replace(activation), state.flight.take())
        };
        drop(replaced);
        let client = self.clone();
        self.inner.app.set_app_check_token_provider(move |request| {
            let client = client.clone();
            async move { client.answer(request).await.map(|token| Some(token.token)) }.boxed_local()
        });
        Ok(())
    }

    async fn start(&self) -> Result<(), FirebaseError> {
        if self.route().await? == Route::Pure {
            self.schedule();
        }
        Ok(())
    }

    async fn answer(&self, request: AppCheckTokenRequest) -> TokenResult {
        if request.limited_use {
            return self.get_limited_use_token().await;
        }
        self.get_token_with(GetTokenOptions {
            force_refresh: request.force_refresh,
            ..GetTokenOptions::default()
        })
        .await
    }

    async fn without_activation(&self, options: GetTokenOptions) -> TokenResult {
        let args = contract::AppCheckGetTokenArgs {
            debug: Some(options.debug),
            ..contract::AppCheckGetTokenArgs::default()
        };
        let pure = Cell::new(false);
        let reply = call_or::<contract::AppCheckGetToken, _>(&args, || async {
            pure.set(true);
            Ok(contract::AppCheckGetTokenReply::default())
        })
        .await?;
        if !pure.get() {
            return token_of(reply);
        }
        if !options.debug {
            return Err(needs_attestation());
        }
        if self.inner.options.debug_token.trim().is_empty() {
            return Err(empty_debug_token());
        }
        let source = AppCheckProvider::Debug {
            token: String::new(),
        };
        self.pure_token(source, options.force_refresh).await
    }

    async fn route(&self) -> Result<Route, FirebaseError> {
        let local = self.local();
        let choice = {
            let mut state = local.borrow_mut();
            let auto_refresh = state.auto_refresh == Some(true);
            let activation = state.activation.as_mut().ok_or_else(not_activated)?;
            let source = activation.source.clone();
            activation
                .route
                .get_or_insert_with(|| {
                    self.clone()
                        .choose_route(source, auto_refresh)
                        .boxed_local()
                        .shared()
                })
                .clone()
        };
        let route = choice.clone().await;
        if route.is_err() {
            let failed = local
                .borrow_mut()
                .activation
                .as_mut()
                .and_then(|activation| take_if_same(&mut activation.route, &choice));
            drop(failed);
        }
        route
    }

    async fn choose_route(
        self,
        source: Option<AppCheckProvider>,
        auto_refresh: bool,
    ) -> Result<Route, FirebaseError> {
        let (provider, debug_token, site_key) = match source {
            Some(AppCheckProvider::Custom(_)) => return Ok(Route::Pure),
            Some(AppCheckProvider::Debug { token }) => {
                let token = Some(self.debug_token(&token)).filter(|token| !token.is_empty());
                ("debug", token, None)
            }
            Some(AppCheckProvider::Native(attestation)) => (attestation.wire_name(), None, None),
            Some(AppCheckProvider::ReCaptchaV3 { site_key }) => ("recaptcha", None, Some(site_key)),
            Some(AppCheckProvider::ReCaptchaEnterprise { site_key }) => {
                ("recaptchaEnterprise", None, Some(site_key))
            }
            Some(AppCheckProvider::Platform(_)) | None => {
                return Err(unavailable(
                    "App Check without a provider for this platform",
                ));
            }
        };
        if site_key.is_some()
            && is_native_supported(contract::AuthRecaptcha::NAME).await
            && default_host()
                .capabilities()
                .is_some_and(|known| known.lists(contract::AuthRecaptcha::NAME))
        {
            return Ok(Route::Pure);
        }
        let args = contract::AppCheckActivateArgs {
            app: self.app_arg(),
            provider: provider.to_owned(),
            debug_token,
            site_key,
            auto_refresh,
        };
        let pure = Cell::new(false);
        call_or::<contract::AppCheckActivate, _>(&args, || async {
            if provider != "debug" {
                return Err(unavailable(&format!("the App Check provider {provider}")));
            }
            pure.set(true);
            Ok(contract::Empty {})
        })
        .await?;
        Ok(if pure.get() {
            Route::Pure
        } else {
            Route::Native
        })
    }

    async fn native_token(&self, args: contract::AppCheckGetTokenArgs) -> TokenResult {
        let reply = call::<contract::AppCheckGetToken>(&*default_host(), &args).await?;
        let token = token_of(reply)?;
        if args.limited_use != Some(true) {
            self.announce(&token);
        }
        Ok(token)
    }

    async fn pure_token(&self, source: AppCheckProvider, force_refresh: bool) -> TokenResult {
        if !force_refresh && let Some(cached) = self.valid_token() {
            return Ok(cached.into());
        }
        let client = self.clone();
        let generation = self.generation();
        self.share(force_refresh, async move {
            let minted = client.mint(&source, false).await?;
            if client.generation() == generation && !client.inner.app.is_deleted() {
                client.keep(&minted);
            }
            Ok(minted.into())
        })
        .await
    }

    async fn share(
        &self,
        forced: bool,
        work: impl Future<Output = TokenResult> + 'static,
    ) -> TokenResult {
        let local = self.local();
        let current = local
            .borrow()
            .flight
            .clone()
            .filter(|flight| flight.forced || !forced);
        let flight = match current {
            Some(flight) => flight,
            None => {
                let flight = Flight {
                    forced,
                    token: work.boxed_local().shared(),
                };
                let weaker = local.borrow_mut().flight.replace(flight.clone());
                drop(weaker);
                flight
            }
        };
        let result = flight.token.clone().await;
        let landed = {
            let mut state = local.borrow_mut();
            match &state.flight {
                Some(now) if now.token.ptr_eq(&flight.token) => state.flight.take(),
                _ => None,
            }
        };
        if landed.is_some()
            && let Err(error) = &result
        {
            self.tell_failure(error);
        }
        result
    }

    async fn mint(
        &self,
        source: &AppCheckProvider,
        limited_use: bool,
    ) -> Result<CachedToken, FirebaseError> {
        match source {
            AppCheckProvider::Custom(provider) => {
                let what = "the custom App Check provider";
                let custom = within(what, provider.get_token(limited_use))
                    .await
                    .map_err(|error| provider_failure(error, what))?;
                if custom.token.is_empty() {
                    return Err(invalid_response(format!("{what} answered without a token")));
                }
                Ok(CachedToken {
                    token: custom.token,
                    expires_at_ms: custom.expire_time_millis,
                })
            }
            AppCheckProvider::Debug { token } => {
                let token = self.debug_token(token);
                if token.trim().is_empty() {
                    return Err(empty_debug_token());
                }
                self.exchange(Claim::Debug(&token), limited_use)
                    .await
                    .map_err(|(_, error)| error)
            }
            AppCheckProvider::ReCaptchaV3 { site_key } => {
                self.exchange_recaptcha(site_key, false, limited_use).await
            }
            AppCheckProvider::ReCaptchaEnterprise { site_key } => {
                self.exchange_recaptcha(site_key, true, limited_use).await
            }
            AppCheckProvider::Native(_) | AppCheckProvider::Platform(_) => {
                Err(unavailable("App Check attestation"))
            }
        }
    }

    async fn exchange_recaptcha(
        &self,
        site_key: &str,
        enterprise: bool,
        limited_use: bool,
    ) -> Result<CachedToken, FirebaseError> {
        let now = self.inner.clock.now_ms();
        let local = self.local();
        let held = local.borrow().throttle;
        if let Some(throttle) = held
            && throttle.until_ms > now
        {
            let wait = throttle.until_ms - now;
            return Err(FirebaseError::new(
                THROTTLED,
                format!("the exchange failed before; it can run again in {wait} ms"),
            ));
        }
        let args = contract::AuthRecaptchaArgs {
            site_key: site_key.to_owned(),
            action: Some(RECAPTCHA_ACTION.to_owned()),
            enterprise: Some(enterprise),
        };
        let reply = call_or::<contract::AuthRecaptcha, _>(&args, || async {
            Err(unavailable("reCAPTCHA"))
        })
        .await
        .map_err(|error| provider_failure(error, "reCAPTCHA"))?;
        let claim = if enterprise {
            Claim::ReCaptchaEnterprise(&reply.token)
        } else {
            Claim::ReCaptchaV3(&reply.token)
        };
        match self.exchange(claim, limited_use).await {
            Ok(token) => {
                local.borrow_mut().throttle = None;
                Ok(token)
            }
            Err((status, error)) => {
                if let Some(status) = status {
                    let failures = held.map_or(0, |throttle| throttle.failures) + 1;
                    let until_ms = self.inner.clock.now_ms() + throttle_delay(status, failures);
                    local.borrow_mut().throttle = Some(Throttle { failures, until_ms });
                }
                Err(error)
            }
        }
    }

    async fn exchange(
        &self,
        claim: Claim<'_>,
        limited_use: bool,
    ) -> Result<CachedToken, (Option<u16>, FirebaseError)> {
        let now = self.inner.clock.now_ms();
        let mut request = exchange_request(
            &self.inner.options.base_url,
            &self.inner.app.options,
            claim,
            limited_use,
        );
        for (name, value) in restricted_key_headers() {
            request = request.header(name, value);
        }
        let response = within(
            "the App Check exchange",
            self.inner.exchange.exchange(request),
        )
        .await
        .map_err(|error| (None, error))?;
        if !response.ok() {
            let debug = matches!(claim, Claim::Debug(_));
            let error = reply_error(response.status(), &response.text(), debug);
            return Err((Some(response.status()), error));
        }
        let reply = parse_token_reply(&response.text()).map_err(|error| (None, error))?;
        Ok(CachedToken {
            token: reply.token,
            expires_at_ms: now.saturating_add(reply.ttl_ms),
        })
    }

    fn keep(&self, minted: &CachedToken) {
        *lock(&self.inner.cache) = Some(minted.clone());
        self.local().borrow_mut().failures = 0;
        self.schedule();
        self.announce(&minted.clone().into());
        self.inner.store.set(&self.store_key(), minted.encode());
    }

    fn schedule(&self) {
        let local = self.local();
        let previous = local.borrow_mut().refresher.take();
        if let Some(previous) = previous {
            previous.cancel();
        }
        let Some(delay) = self.next_refresh(&local.borrow()) else {
            return;
        };
        if try_os().is_none() {
            return;
        }
        let client = Arc::downgrade(&self.inner);
        let refresher = Owner::detached().run(|| {
            spawn(async move {
                timer(Duration::from_millis(delay)).await;
                if let Some(inner) = client.upgrade() {
                    Self { inner }.refresh().await;
                }
            })
        });
        local.borrow_mut().refresher = Some(refresher);
    }

    fn next_refresh(&self, state: &Local) -> Option<u64> {
        if state.auto_refresh != Some(true) || state.activation.is_none() {
            return None;
        }
        if state.failures > 0 {
            return Some(retry_delay(state.failures));
        }
        let cached = lock(&self.inner.cache);
        Some(cached.as_ref().map_or(0, |cached| {
            refresh_delay(
                cached
                    .expires_at_ms
                    .saturating_sub(self.inner.clock.now_ms()),
            )
        }))
    }

    async fn refresh(&self) {
        let own_handle = self.local().borrow_mut().refresher.take();
        drop(own_handle);
        let generation = self.generation();
        let Ok(source) = self.source() else {
            return;
        };
        let forced = self.valid_token().is_some();
        if self.pure_token(source, forced).await.is_err() && self.generation() == generation {
            self.local().borrow_mut().failures += 1;
            self.schedule();
        }
    }

    fn native_changed(&self, payload: &JsonValue) {
        let Ok(event) =
            serde_json::from_value::<contract::AppCheckTokenChangedEvent>(payload.clone())
        else {
            return;
        };
        if event.app == self.inner.app.name {
            self.announce(&AppCheckToken {
                token: event.token,
                expires_at_ms: u64::try_from(event.expires_at_ms).ok(),
            });
        }
    }

    fn announce(&self, token: &AppCheckToken) {
        self.local().borrow_mut().latest = Some(token.clone());
        self.tell(token, |_| true);
    }

    fn replay(&self, id: u64) {
        let now = self.inner.clock.now_ms();
        let latest = self.local().borrow().latest.clone();
        let valid = latest.filter(|token| token.expires_at_ms.is_none_or(|expires| now < expires));
        if let Some(token) = valid {
            self.tell(&token, |known| known == id);
        }
    }

    fn tell(&self, token: &AppCheckToken, chosen: impl Fn(u64) -> bool) {
        let listeners: Vec<_> = self
            .local()
            .borrow_mut()
            .listeners
            .iter_mut()
            .filter(|one| chosen(one.id) && one.heard.as_ref() != Some(&token.token))
            .map(|one| {
                one.heard = Some(token.token.clone());
                Rc::clone(&one.listener)
            })
            .collect();
        for listener in listeners {
            listener(Ok(token));
        }
    }

    fn tell_failure(&self, error: &FirebaseError) {
        let listeners: Vec<_> = self
            .local()
            .borrow()
            .listeners
            .iter()
            .map(|one| Rc::clone(&one.listener))
            .collect();
        for listener in listeners {
            listener(Err(error));
        }
    }

    fn share_with_app(&self) {
        let previous = shared_for(&self.inner.app);
        if previous
            .as_ref()
            .is_some_and(|known| known.inner.id == self.inner.id)
        {
            return;
        }
        if let Some(previous) = previous {
            previous.deactivate();
        }
        let replaced = SHARED.with_borrow_mut(|shared| {
            let index = shared
                .iter()
                .position(|client| Arc::ptr_eq(&client.inner.app, &self.inner.app));
            let replaced = index.map(|index| shared.remove(index));
            shared.push(self.clone());
            replaced
        });
        drop(replaced);
        self.dispose_with_app();
    }

    fn dispose_with_app(&self) {
        let local = self.local();
        if self.inner.app.is_deleted() || local.borrow().disposer.is_some() {
            return;
        }
        let client = Arc::downgrade(&self.inner);
        let disposer = self.inner.app.on_delete(move || {
            if let Some(inner) = client.upgrade() {
                Self { inner }.dispose();
            }
        });
        local.borrow_mut().disposer = Some(disposer);
    }

    fn dispose(&self) {
        self.deactivate();
        let shared = SHARED.with_borrow_mut(|shared| {
            let index = shared
                .iter()
                .position(|client| client.inner.id == self.inner.id)?;
            Some(shared.remove(index))
        });
        let local = self.local();
        let events = local.borrow_mut().events.take();
        let listeners = std::mem::take(&mut local.borrow_mut().listeners);
        drop((shared, events, listeners));
    }

    fn deactivate(&self) {
        let local = self.local();
        let activation = local.borrow_mut().activation.take();
        let refresher = local.borrow_mut().refresher.take();
        drop(activation);
        if let Some(refresher) = refresher {
            refresher.cancel();
        }
    }

    fn local(&self) -> Rc<RefCell<Local>> {
        local(self.inner.id)
    }

    fn generation(&self) -> Option<u64> {
        let local = self.local();
        let state = local.borrow();
        state.activation.as_ref().map(|active| active.generation)
    }

    fn source(&self) -> Result<AppCheckProvider, FirebaseError> {
        let local = self.local();
        let state = local.borrow();
        state
            .activation
            .as_ref()
            .and_then(|active| active.source.clone())
            .ok_or_else(not_activated)
    }

    fn valid_token(&self) -> Option<CachedToken> {
        let now = self.inner.clock.now_ms();
        lock(&self.inner.cache)
            .clone()
            .filter(|cached| now < cached.expires_at_ms)
    }

    fn debug_token(&self, token: &str) -> String {
        if token.is_empty() {
            return self.inner.options.debug_token.clone();
        }
        token.to_owned()
    }

    fn app_arg(&self) -> Option<String> {
        (self.inner.app.name != DEFAULT_APP).then(|| self.inner.app.name.clone())
    }

    fn store_key(&self) -> String {
        let options = &self.inner.app.options;
        store_key(&options.project_id, &options.app_id)
    }

    fn check_active(&self) -> Result<(), FirebaseError> {
        if !self.inner.app.is_deleted() {
            return Ok(());
        }
        Err(FirebaseError::new(
            APP_DELETED,
            format!("the app `{}` was deleted", self.inner.app.name),
        ))
    }
}

fn take_if_same(slot: &mut Option<Choice>, choice: &Choice) -> Option<Choice> {
    if slot.as_ref().is_some_and(|known| known.ptr_eq(choice)) {
        return slot.take();
    }
    None
}

fn token_of(reply: contract::AppCheckGetTokenReply) -> TokenResult {
    if reply.token.is_empty() {
        return Err(invalid_response(format!(
            "`{NATIVE_GET_TOKEN}` answered without a token"
        )));
    }
    Ok(AppCheckToken {
        token: reply.token,
        expires_at_ms: reply
            .expires_at_ms
            .and_then(|expires| u64::try_from(expires).ok()),
    })
}

fn restricted_key_headers() -> Vec<(String, String)> {
    let Some(capabilities) = default_host().capabilities() else {
        return Vec::new();
    };
    let Some(application_id) = capabilities.application_id else {
        return Vec::new();
    };
    match capabilities.platform.as_str() {
        "web" => Vec::new(),
        "android" => {
            let certificate = capabilities.signing_sha1;
            std::iter::once(("X-Android-Package".to_owned(), application_id))
                .chain(certificate.map(|sha1| ("X-Android-Cert".to_owned(), sha1)))
                .collect()
        }
        _ => vec![("X-Ios-Bundle-Identifier".to_owned(), application_id)],
    }
}

pub struct NativeAppCheck {
    host: Arc<dyn FirebaseHost>,
}

impl NativeAppCheck {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self { host }
    }

    pub async fn get_token(&self, debug: bool) -> Result<AppCheckToken, FirebaseError> {
        if !self.host.available() {
            return Err(FirebaseError::from_host_code(
                "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
                "Firebase App Check needs the native tier: an iOS/Android host with \
                 firebase.appCheck.* handlers",
            ));
        }
        let reply = self
            .host
            .call(NATIVE_GET_TOKEN, json!({ "debug": debug }))
            .await?;
        let token = reply
            .get("token")
            .and_then(JsonValue::as_str)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                invalid_response(format!("`{NATIVE_GET_TOKEN}` answered without a token"))
            })?
            .to_owned();
        Ok(AppCheckToken {
            token,
            expires_at_ms: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::store::MemoryStore;
    use crate::transport::RecordingExchange;
    use nsh_firebase_core::initialize_app;

    fn app(name: &str) -> Arc<FirebaseApp> {
        initialize_app(nsh_firebase_core::FirebaseOptions::demo(), name).unwrap()
    }

    fn demo_key() -> String {
        store_key("demo-nsh", "1:000000000000:web:demo-nsh")
    }

    fn recording(name: &str) -> (AppCheck, Arc<RecordingExchange>, Arc<ManualClock>) {
        let exchange = Arc::new(RecordingExchange::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let client = AppCheck::with_parts(
            &app(name),
            Arc::clone(&exchange) as Arc<dyn Exchange>,
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::new(MemoryStore::new()),
            AppCheckOptions::debug("secret-1"),
        );
        (client, exchange, clock)
    }

    struct RecordingHost {
        calls: Mutex<Vec<(String, JsonValue)>>,
        reply: Mutex<Result<JsonValue, FirebaseError>>,
    }

    impl RecordingHost {
        fn answers_with(reply: Result<JsonValue, FirebaseError>) -> Arc<Self> {
            Arc::new(Self {
                calls: Mutex::new(Vec::new()),
                reply: Mutex::new(reply),
            })
        }

        fn calls(&self) -> Vec<(String, JsonValue)> {
            self.calls.lock().expect("recording host lock").clone()
        }
    }

    impl FirebaseHost for RecordingHost {
        fn call(&self, name: &str, args: JsonValue) -> nsh_firebase_core::host::HostCallFuture {
            self.calls
                .lock()
                .expect("recording host lock")
                .push((name.to_owned(), args));
            let reply = self.reply.lock().expect("recording host lock").clone();
            Box::pin(async move { reply })
        }

        fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_token_is_issued_cached_and_reissued_after_expiry() {
        let (client, exchange, clock) = recording("app-check-issue-test");
        exchange.answer(200, r#"{"token":"tok-1","ttl":"1800s"}"#);
        let first = client.get_token(true).await.unwrap();
        assert_eq!(
            first,
            AppCheckToken {
                token: "tok-1".to_owned(),
                expires_at_ms: Some(1_801_000),
            }
        );
        let second = client.get_token(true).await.unwrap();
        assert_eq!(second, first);
        assert_eq!(exchange.requests().len(), 1);
        clock.advance(1_800_000);
        exchange.answer(200, r#"{"token":"tok-2","ttl":"1800s"}"#);
        let third = client.get_token(true).await.unwrap();
        assert_eq!(third.token, "tok-2");
        assert_eq!(third.expires_at_ms, Some(3_601_000));
        assert_eq!(exchange.requests().len(), 2);
    }

    #[tokio::test]
    async fn the_exchange_request_matches_the_wire() {
        let (client, exchange, _) = recording("app-check-wire-test");
        exchange.answer(200, r#"{"token":"tok","ttl":"1800s"}"#);
        client.get_token(true).await.unwrap();
        let requests = exchange.requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.url,
            "https://firebaseappcheck.googleapis.com/v1/projects/demo-nsh/apps/1:000000000000:web:demo-nsh:exchangeDebugToken?key=demo-nsh-fake-api-key"
        );
        assert_eq!(
            request.headers,
            vec![("Content-Type".to_owned(), "application/json".to_owned())]
        );
        assert_eq!(
            String::from_utf8(match &request.body {
                nsh_core::platform::HttpBody::Bytes(bytes) => bytes.clone(),
                _ => panic!("the exchange carries bytes"),
            })
            .unwrap(),
            r#"{"debug_token":"secret-1"}"#
        );
    }

    #[tokio::test]
    async fn a_restored_record_answers_without_a_request() {
        let store = Arc::new(MemoryStore::seeded([(
            demo_key(),
            CachedToken {
                token: "stored-tok".to_owned(),
                expires_at_ms: 2_000,
            }
            .encode(),
        )]));
        let exchange = Arc::new(RecordingExchange::new());
        let clock = Arc::new(ManualClock::new(1_000));
        let client = AppCheck::with_parts(
            &app("app-check-restore-test"),
            Arc::clone(&exchange) as Arc<dyn Exchange>,
            Arc::clone(&clock) as Arc<dyn Clock>,
            Arc::clone(&store) as Arc<dyn KeyValueStore>,
            AppCheckOptions::debug("secret-1"),
        );
        let token = client.get_token(true).await.unwrap();
        assert_eq!(
            token,
            AppCheckToken {
                token: "stored-tok".to_owned(),
                expires_at_ms: Some(2_000),
            }
        );
        assert!(exchange.requests().is_empty());
    }

    #[tokio::test]
    async fn a_corrupt_or_expired_record_exchanges_instead() {
        let (client, exchange, _clock) = recording("app-check-corrupt-test");
        client.inner.store.set(&demo_key(), "not json".to_owned());
        client.restore();
        exchange.answer(200, r#"{"token":"fresh","ttl":"60s"}"#);
        let token = client.get_token(true).await.unwrap();
        assert_eq!(token.token, "fresh");
        assert_eq!(exchange.requests().len(), 1);

        let (client, exchange, _clock) = recording("app-check-expired-test");
        client.inner.store.set(
            &demo_key(),
            CachedToken {
                token: "stale".to_owned(),
                expires_at_ms: 999,
            }
            .encode(),
        );
        client.restore();
        exchange.answer(200, r#"{"token":"renewed","ttl":"60s"}"#);
        let token = client.get_token(true).await.unwrap();
        assert_eq!(token.token, "renewed");
        assert_eq!(exchange.requests().len(), 1);
    }

    #[tokio::test]
    async fn failures_map_to_their_stable_codes() {
        let (client, exchange, _) = recording("app-check-fail-test");
        exchange.answer(
            403,
            r#"{"error":{"code":403,"message":"App attestation failed.","status":"PERMISSION_DENIED"}}"#,
        );
        let error = client.get_token(true).await.unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_DEBUG_TOKEN);
        assert!(error.message.contains("App attestation failed."));

        exchange.answer(500, "{}");
        let error = client.get_token(true).await.unwrap_err();
        assert_eq!(error.code, crate::error::EXCHANGE_FAILED);

        exchange.answer(200, r#"{"token":"tok","ttl":"soon"}"#);
        let error = client.get_token(true).await.unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_RESPONSE);
        assert!(client.inner.store.get(&demo_key()).is_none());

        exchange.fail(FirebaseError::from_transport_message(
            "fetch POST https://firebaseappcheck.googleapis.com/ is not granted: add \
             firebaseappcheck.googleapis.com to capabilities.network",
        ));
        let error = client.get_token(true).await.unwrap_err();
        assert_eq!(error.code, nsh_firebase_core::error::ACCESS_DENIED);
    }

    #[tokio::test]
    async fn the_pure_tier_refuses_attestation_and_an_empty_debug_token() {
        let (client, exchange, _) = recording("app-check-refuse-test");
        let error = client.get_token(false).await.unwrap_err();
        assert_eq!(error.code, crate::error::NEEDS_ATTESTATION);
        assert!(error.message.contains("DeviceCheck"));
        assert!(exchange.requests().is_empty());

        let exchange = Arc::new(RecordingExchange::new());
        let client = AppCheck::with_parts(
            &app("app-check-empty-token-test"),
            Arc::clone(&exchange) as Arc<dyn Exchange>,
            Arc::new(ManualClock::new(0)),
            Arc::new(MemoryStore::new()),
            AppCheckOptions::debug("  "),
        );
        let error = client.get_token(true).await.unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert!(exchange.requests().is_empty());
    }

    #[tokio::test]
    async fn the_native_tier_routes_the_contract_call() {
        let host = RecordingHost::answers_with(Ok(json!({ "token": "native-tok" })));
        let native = NativeAppCheck::new(Arc::clone(&host) as Arc<dyn FirebaseHost>);
        let token = native.get_token(true).await.unwrap();
        assert_eq!(token.token, "native-tok");
        assert_eq!(token.expires_at_ms, None);
        assert_eq!(
            host.calls(),
            vec![(
                "firebase.appCheck.getToken".to_owned(),
                json!({"debug": true})
            )]
        );
        native.get_token(false).await.unwrap();
        assert_eq!(
            host.calls()[1],
            (
                "firebase.appCheck.getToken".to_owned(),
                json!({"debug": false})
            )
        );
    }

    #[tokio::test]
    async fn a_native_reply_without_a_token_is_a_clear_error() {
        let host = RecordingHost::answers_with(Ok(json!({})));
        let native = NativeAppCheck::new(Arc::clone(&host) as Arc<dyn FirebaseHost>);
        let error = native.get_token(true).await.unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_RESPONSE);
        assert!(error.message.contains("answered without a token"));
    }

    #[tokio::test]
    async fn native_failures_map_their_host_codes() {
        let host = RecordingHost::answers_with(Err(FirebaseError::from_host_code(
            "ERR_NSH_HOST_ERROR",
            "`firebase.appCheck.getToken` unhandled",
        )));
        let native = NativeAppCheck::new(Arc::clone(&host) as Arc<dyn FirebaseHost>);
        let error = native.get_token(true).await.unwrap_err();
        assert_eq!(error.code, nsh_firebase_core::error::HOST_ERROR);
        assert!(error.message.contains("unhandled"));

        let native = NativeAppCheck::new(Arc::new(nsh_firebase_core::PureHost));
        let error = native.get_token(true).await.unwrap_err();
        assert_eq!(error.code, nsh_firebase_core::error::UNAVAILABLE);
        assert_eq!(
            error.native_code.as_deref(),
            Some("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM")
        );
        assert!(error.message.contains("firebase.appCheck.*"));
    }
}
