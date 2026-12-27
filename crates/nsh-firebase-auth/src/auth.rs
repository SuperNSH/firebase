use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    mem::ManuallyDrop,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::future::{FutureExt, LocalBoxFuture, Shared, WeakShared};
use nsh_core::{
    element::{Spawned, create_root, set_timeout},
    platform::HttpRequest,
    prelude::{Owner, Signal, locale, signal, spawn, try_os},
};
use nsh_firebase_core::{
    EmulatedService, EmulatorEndpoint, FirebaseApp, FirebaseError, FirebaseService, LogLevel,
    RequestHeaderOptions, Subscription,
    error::{NETWORK, TIMEOUT},
    lock, logging, send,
};
use serde_json::{Value as JsonValue, json};

use crate::{
    constants::OperationType,
    credentials::{AuthCredential, Exchange, ExchangeMode, OAuthCredential, require_text},
    enterprise,
    error::{
        ACCOUNT_EXISTS_WITH_DIFFERENT_CREDENTIAL, CREDENTIAL_ALREADY_IN_USE, INTERNAL_ERROR,
        INVALID_EMULATOR_SCHEME, INVALID_RESPONSE, MISSING_RECAPTCHA_TOKEN,
        MULTI_FACTOR_AUTH_REQUIRED, NO_CURRENT_USER, PROVIDER_ALREADY_LINKED, REQUEST_FAILED,
        TENANT_ID_MISMATCH, USER_MISMATCH, USER_NOT_FOUND, is_session_lost, is_session_refused,
        wire_error,
    },
    mfa::{MultiFactorResolver, PendingSignIn, factors_of},
    settings::AuthSettings,
    store::{EngineStore, KeyValueStore, decode, encode, store_key},
    user::{IdTokenResult, now_ms},
    wire::{
        firebase_claim, form_encode, list_of, merged, missing, parse_reply, parse_session,
        refresh_form_body, text_of, uid_from_id_token,
    },
};

pub use crate::{
    credentials::{Credential, ToAuthCredential},
    user::AuthUser,
};

pub const REFRESH_MARGIN_MS: u64 = 5 * 60 * 1000;

const FIRST_RETRY: Duration = Duration::from_secs(30);
const LAST_RETRY: Duration = Duration::from_secs(960);
const NAMED_BY_TOKEN: [&str; 3] = ["accounts:lookup", "accounts:update", "accounts:delete"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdditionalUserInfo {
    pub is_new_user: bool,
    pub provider_id: Option<String>,
    pub profile: Option<JsonValue>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserCredential {
    pub user: AuthUser,
    pub provider_id: Option<String>,
    pub operation_type: OperationType,
    pub additional_user_info: AdditionalUserInfo,
    pub credential: Option<AuthCredential>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmulatorConfig {
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub disable_warnings: bool,
}

#[derive(Clone)]
pub struct Auth {
    inner: Arc<Inner>,
}

struct Inner {
    id: u64,
    app: Arc<FirebaseApp>,
    store: Mutex<Arc<dyn KeyValueStore>>,
    user: Signal<Option<AuthUser>>,
    ready: AtomicBool,
    generation: AtomicU64,
    settings: AuthSettings,
    config: Mutex<Config>,
    refused: Mutex<Option<Refused>>,
    resend_tokens: Mutex<HashMap<String, String>>,
}

#[derive(Clone, Default)]
struct Config {
    language_code: Option<String>,
    tenant_id: Option<String>,
    recaptcha_key: Option<String>,
    custom_auth_domain: Option<String>,
    emulator_warnings_disabled: bool,
}

struct Refused {
    code: String,
    credential: Option<AuthCredential>,
    pending: Option<PendingSignIn>,
}

type Listener = Rc<dyn Fn(Option<&AuthUser>)>;
type Permission = Rc<dyn Fn(Option<&AuthUser>) -> Result<(), FirebaseError>>;
type Undo = Rc<dyn Fn()>;
type Refresh = LocalBoxFuture<'static, Result<AuthUser, FirebaseError>>;

#[derive(Clone, Copy)]
enum Watched {
    State,
    Token,
    User,
}

impl Watched {
    fn same(self, before: Option<&AuthUser>, now: Option<&AuthUser>) -> bool {
        match self {
            Self::State => before.map(|user| &user.uid) == now.map(|user| &user.uid),
            Self::Token => before.map(|user| &user.id_token) == now.map(|user| &user.id_token),
            Self::User => before == now,
        }
    }
}

struct Observer {
    id: u64,
    watched: Watched,
    seen: Option<Option<AuthUser>>,
    next: Listener,
}

struct Blocker {
    id: u64,
    callback: Permission,
    on_abort: Option<Undo>,
}

struct Flight {
    generation: u64,
    refresh: WeakShared<Refresh>,
}

#[derive(Default)]
struct Local {
    observers: Vec<Observer>,
    blockers: Vec<Blocker>,
    next_id: u64,
    flight: Option<Flight>,
    timer: Option<Spawned<()>>,
    retry: Duration,
    notified_token: Option<String>,
    _disposer: Option<Subscription>,
}

thread_local! {
    static LOCALS: RefCell<HashMap<u64, Local>> = RefCell::new(HashMap::new());
    static INSTANCES: RefCell<Vec<Weak<Inner>>> = const { RefCell::new(Vec::new()) };
    static KEPT: RefCell<Vec<ManuallyDrop<Auth>>> = const { RefCell::new(Vec::new()) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn auth_of(app: &Arc<FirebaseApp>) -> Option<Auth> {
    let alive: Vec<Arc<Inner>> = INSTANCES
        .try_with(|instances| {
            instances
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .collect()
        })
        .unwrap_or_default();
    alive
        .into_iter()
        .rev()
        .find(|inner| Arc::ptr_eq(&inner.app, app))
        .map(|inner| Auth { inner })
}

pub fn get_auth(app: &Arc<FirebaseApp>) -> Auth {
    initialize_auth(app, Arc::new(EngineStore))
}

pub fn initialize_auth(app: &Arc<FirebaseApp>, store: Arc<dyn KeyValueStore>) -> Auth {
    if let Some(auth) = auth_of(app) {
        return auth;
    }
    let auth = Auth::new(Arc::clone(app), store);
    KEPT.with_borrow_mut(|kept| kept.push(ManuallyDrop::new(auth.clone())));
    auth
}

fn forget(id: u64) {
    let _ = INSTANCES.try_with(|instances| {
        instances
            .borrow_mut()
            .retain(|known| known.upgrade().is_some_and(|inner| inner.id != id))
    });
    let local = LOCALS.try_with(|locals| locals.borrow_mut().remove(&id));
    drop(local);
    let kept = KEPT.try_with(|kept| {
        let mut kept = kept.borrow_mut();
        let index = kept.iter().position(|auth| auth.inner.id == id)?;
        Some(ManuallyDrop::into_inner(kept.remove(index)))
    });
    drop(kept);
}

impl Drop for Inner {
    fn drop(&mut self) {
        let local = LOCALS.try_with(|locals| locals.borrow_mut().remove(&self.id));
        drop(local);
    }
}

struct Held {
    user: AuthUser,
    generation: Option<u64>,
}

impl fmt::Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Auth")
            .field("app", &self.inner.app.name)
            .field("signed_in", &self.signed_in().is_some())
            .finish_non_exhaustive()
    }
}

impl Auth {
    pub fn new(app: Arc<FirebaseApp>, store: Arc<dyn KeyValueStore>) -> Self {
        let (_, user) = create_root(|| signal(None::<AuthUser>));
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let config = Config {
            custom_auth_domain: app.options.auth_domain.clone(),
            ..Config::default()
        };
        let auth = Self {
            inner: Arc::new(Inner {
                id,
                app: Arc::clone(&app),
                store: Mutex::new(store),
                user,
                ready: AtomicBool::new(false),
                generation: AtomicU64::new(0),
                settings: AuthSettings::default(),
                config: Mutex::new(config),
                refused: Mutex::new(None),
                resend_tokens: Mutex::new(HashMap::new()),
            }),
        };
        let local = Local {
            retry: FIRST_RETRY,
            _disposer: Some(app.on_delete(move || forget(id))),
            ..Local::default()
        };
        LOCALS.with_borrow_mut(|locals| locals.insert(id, local));
        INSTANCES.with_borrow_mut(|instances| {
            instances.retain(|known| known.strong_count() > 0);
            instances.push(Arc::downgrade(&auth.inner));
        });
        let owner = Arc::downgrade(&app);
        app.set_auth_token_provider(move |force_refresh| {
            let auth = owner.upgrade().and_then(|app| auth_of(&app));
            async move {
                match auth {
                    Some(auth) => auth.session_token(force_refresh).await,
                    None => Ok(None),
                }
            }
            .boxed_local()
        });
        auth.restore();
        auth
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.inner.app
    }

    pub fn name(&self) -> &str {
        &self.inner.app.name
    }

    pub fn settings(&self) -> &AuthSettings {
        &self.inner.settings
    }

    pub fn language_code(&self) -> Option<String> {
        lock(&self.inner.config).language_code.clone()
    }

    pub fn set_language_code(&self, language_code: Option<&str>) {
        lock(&self.inner.config).language_code = language_code.map(str::to_owned);
    }

    pub fn use_device_language(&self) {
        if try_os().is_some() {
            self.set_language_code(Some(locale().as_str()));
        }
    }

    pub fn tenant_id(&self) -> Option<String> {
        lock(&self.inner.config).tenant_id.clone()
    }

    pub fn set_tenant_id(&self, tenant_id: Option<&str>) {
        let mut config = lock(&self.inner.config);
        config.tenant_id = tenant_id.map(str::to_owned);
        config.recaptcha_key = None;
    }

    pub(crate) fn keep_recaptcha_key(&self, key: Option<String>) {
        lock(&self.inner.config).recaptcha_key = key;
    }

    fn recaptcha_key(&self) -> Option<String> {
        lock(&self.inner.config).recaptcha_key.clone()
    }

    pub fn custom_auth_domain(&self) -> Option<String> {
        lock(&self.inner.config).custom_auth_domain.clone()
    }

    pub fn set_custom_auth_domain(&self, domain: Option<&str>) {
        lock(&self.inner.config).custom_auth_domain = domain.map(str::to_owned);
    }

    pub fn get_custom_auth_domain(&self) -> String {
        self.custom_auth_domain()
            .unwrap_or_else(|| format!("{}.firebaseapp.com", self.inner.app.options.project_id))
    }

    pub fn emulator_config(&self) -> Option<EmulatorConfig> {
        let url = self.service_url(FirebaseService::IdentityToolkit);
        let address = url
            .strip_prefix("http://")?
            .strip_suffix("/identitytoolkit.googleapis.com")?;
        let (host, port) = address.rsplit_once(':')?;
        Some(EmulatorConfig {
            protocol: "http".to_owned(),
            host: host.to_owned(),
            port: port.parse().ok()?,
            disable_warnings: lock(&self.inner.config).emulator_warnings_disabled,
        })
    }

    pub fn use_emulator(&self, url: &str, disable_warnings: bool) -> Result<(), FirebaseError> {
        let (host, port) = emulator_address(url).ok_or_else(|| {
            FirebaseError::new(
                INVALID_EMULATOR_SCHEME,
                "the emulator address must be http://host:port",
            )
        })?;
        lock(&self.inner.config).emulator_warnings_disabled = disable_warnings;
        let endpoint = EmulatorEndpoint {
            host: Some(host),
            port,
        };
        self.inner
            .app
            .connect_emulator(EmulatedService::Auth, endpoint);
        Ok(())
    }

    pub fn user(&self) -> Signal<Option<AuthUser>> {
        self.inner.user
    }

    pub fn current_user(&self) -> Option<AuthUser> {
        self.inner.user.get()
    }

    pub fn state_ready(&self) -> bool {
        self.inner.ready.load(Ordering::Acquire)
    }

    pub fn restore(&self) {
        let text = self.store().get(&store_key(self.name()));
        let user = text.as_deref().and_then(decode);
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        self.inner.ready.store(true, Ordering::Release);
        self.announce(user);
    }

    pub fn set_persistence(&self, store: Arc<dyn KeyValueStore>) {
        let previous = std::mem::replace(&mut *lock(&self.inner.store), Arc::clone(&store));
        self.save(self.signed_in().as_ref());
        if !Arc::ptr_eq(&previous, &store) {
            previous.remove(&store_key(self.name()));
        }
    }

    pub async fn use_user_access_group(&self, group: Option<&str>) -> Result<(), FirebaseError> {
        let key = store_key(self.name());
        self.store().use_access_group(group, &key).await?;
        self.restore();
        Ok(())
    }

    pub async fn create_user_with_email_and_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<AuthUser, FirebaseError> {
        Ok(self.create_account(email, password).await?.user)
    }

    pub async fn sign_in_with_email_and_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<AuthUser, FirebaseError> {
        let credential = Credential::Password {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        self.sign_in_with_credential(&credential).await
    }

    pub async fn sign_in_anonymously(&self) -> Result<AuthUser, FirebaseError> {
        Ok(self.sign_in_anonymous().await?.user)
    }

    pub async fn sign_in_with_custom_token(&self, token: &str) -> Result<AuthUser, FirebaseError> {
        self.sign_in_with_credential(&Credential::CustomToken(token.to_owned()))
            .await
    }

    pub async fn sign_in_with_credential(
        &self,
        credential: &impl ToAuthCredential,
    ) -> Result<AuthUser, FirebaseError> {
        Ok(self.sign_in(&credential.to_auth_credential()?).await?.user)
    }

    pub fn refresh_due(&self) -> bool {
        self.current_user()
            .is_some_and(|user| now_ms() >= user.next_refresh_at_ms)
    }

    pub fn next_refresh_at_ms(&self) -> Option<u64> {
        self.current_user().map(|user| user.next_refresh_at_ms)
    }

    pub async fn refresh_now(&self) -> Result<AuthUser, FirebaseError> {
        let user = self.signed_in().ok_or_else(|| {
            FirebaseError::new(NO_CURRENT_USER, "no user is signed in; nothing to refresh")
        })?;
        let mut held = self.hold(&user);
        self.refresh(&mut held).await?;
        Ok(held.user)
    }

    pub fn sign_out(&self) {
        if self.try_sign_out().is_err() {
            warn("a before_auth_state_changed callback refused the sign-out");
        }
    }

    pub fn try_sign_out(&self) -> Result<(), FirebaseError> {
        self.permit(None)?;
        self.show(None);
        Ok(())
    }

    pub fn on_auth_state_changed(
        &self,
        next: impl Fn(Option<&AuthUser>) + 'static,
    ) -> Subscription {
        self.observe(Watched::State, Rc::new(next))
    }

    pub fn on_id_token_changed(&self, next: impl Fn(Option<&AuthUser>) + 'static) -> Subscription {
        self.observe(Watched::Token, Rc::new(next))
    }

    pub fn on_user_changed(&self, next: impl Fn(Option<&AuthUser>) + 'static) -> Subscription {
        self.observe(Watched::User, Rc::new(next))
    }

    pub fn before_auth_state_changed(
        &self,
        callback: impl Fn(Option<&AuthUser>) -> Result<(), FirebaseError> + 'static,
        on_abort: Option<Rc<dyn Fn()>>,
    ) -> Subscription {
        let id = self.inner.id;
        let blocker = self.with_local(|local| {
            local.next_id += 1;
            local.blockers.push(Blocker {
                id: local.next_id,
                callback: Rc::new(callback),
                on_abort,
            });
            local.next_id
        });
        Subscription::new(move || {
            let removed = take_local(id, |local| {
                let index = local
                    .blockers
                    .iter()
                    .position(|known| Some(known.id) == blocker)?;
                Some(local.blockers.remove(index))
            });
            drop(removed);
        })
    }

    pub fn update_current_user(&self, user: Option<&AuthUser>) -> Result<(), FirebaseError> {
        let Some(user) = user else {
            return self.try_sign_out();
        };
        self.check_tenant(user.tenant_id.as_deref())?;
        let held = self.hold(user);
        self.permit(Some(&held.user))?;
        self.show(Some(held.user));
        Ok(())
    }

    pub async fn get_id_token(
        &self,
        user: &AuthUser,
        force_refresh: bool,
    ) -> Result<String, FirebaseError> {
        self.fresh_token(&mut self.hold(user), force_refresh).await
    }

    pub async fn get_id_token_result(
        &self,
        user: &AuthUser,
        force_refresh: bool,
    ) -> Result<IdTokenResult, FirebaseError> {
        Ok(IdTokenResult::of(
            self.get_id_token(user, force_refresh).await?,
        ))
    }

    pub async fn reload(&self, user: &AuthUser) -> Result<AuthUser, FirebaseError> {
        let mut held = self.hold(user);
        self.lookup(&mut held).await?;
        Ok(held.user)
    }

    pub async fn delete_user(&self, user: &AuthUser) -> Result<(), FirebaseError> {
        let mut held = self.hold(user);
        self.user_post(&mut held, "v1", "accounts:delete", json!({}))
            .await?;
        self.lose(&held);
        Ok(())
    }

    pub async fn link_with_credential(
        &self,
        user: &AuthUser,
        credential: &impl ToAuthCredential,
    ) -> Result<UserCredential, FirebaseError> {
        let credential = credential.to_auth_credential()?;
        let provider = credential.provider_id();
        let held = self.hold(user);
        if held
            .user
            .provider_data
            .iter()
            .any(|info| info.provider_id == provider)
        {
            return Err(FirebaseError::new(
                PROVIDER_ALREADY_LINKED,
                format!("the account already has the provider {provider}"),
            ));
        }
        self.join(held, &credential, ExchangeMode::Link).await
    }

    pub async fn reauthenticate_with_credential(
        &self,
        user: &AuthUser,
        credential: &impl ToAuthCredential,
    ) -> Result<UserCredential, FirebaseError> {
        let credential = credential.to_auth_credential()?;
        let mut held = self.hold(user);
        let reply = self
            .exchange(&credential, ExchangeMode::Reauthenticate, Some(&mut held))
            .await
            .map_err(|error| {
                if error.code == USER_NOT_FOUND {
                    another_account()
                } else {
                    error
                }
            })?;
        if text_of(&reply, "idToken").is_none() {
            return Err(missing("idToken"));
        }
        self.take(&mut held, &reply).await?;
        Ok(credential_for(
            OperationType::Reauthenticate,
            held.user,
            &reply,
            Some(&credential),
        ))
    }

    pub fn credential_from_error(&self, error: &FirebaseError) -> Option<AuthCredential> {
        lock(&self.inner.refused)
            .as_ref()
            .filter(|refused| refused.code == error.code)
            .and_then(|refused| refused.credential.clone())
    }

    pub fn multi_factor_resolver(&self, error: &FirebaseError) -> Option<MultiFactorResolver> {
        let pending = lock(&self.inner.refused)
            .as_ref()
            .filter(|refused| refused.code == error.code)
            .and_then(|refused| refused.pending.clone())?;
        Some(MultiFactorResolver::new(self.clone(), pending))
    }

    pub(crate) async fn create_account(
        &self,
        email: &str,
        password: &str,
    ) -> Result<UserCredential, FirebaseError> {
        require_text(email, "email")?;
        require_text(password, "password")?;
        let body = json!({ "email": email, "password": password, "returnSecureToken": true });
        let reply = self.post("v1", "accounts:signUp", body).await?;
        self.finish_sign_in(&reply, None, false).await
    }

    pub(crate) async fn sign_in_anonymous(&self) -> Result<UserCredential, FirebaseError> {
        if let Some(user) = self.signed_in().filter(|user| user.is_anonymous) {
            return Ok(UserCredential {
                user,
                provider_id: None,
                operation_type: OperationType::SignIn,
                additional_user_info: AdditionalUserInfo::default(),
                credential: None,
            });
        }
        let body = json!({ "returnSecureToken": true });
        let reply = self.post("v1", "accounts:signUp", body).await?;
        self.finish_sign_in(&reply, None, true).await
    }

    pub(crate) async fn sign_in(
        &self,
        credential: &AuthCredential,
    ) -> Result<UserCredential, FirebaseError> {
        if let AuthCredential::Email(email) = credential
            && email.is_link()
        {
            self.check_tenant(email.tenant_id.as_deref())?;
        }
        let reply = self
            .exchange(credential, ExchangeMode::SignIn, None)
            .await?;
        self.finish_sign_in(&reply, Some(credential), false).await
    }

    pub(crate) async fn link(
        &self,
        user: &AuthUser,
        credential: &AuthCredential,
        mode: ExchangeMode,
    ) -> Result<UserCredential, FirebaseError> {
        self.join(self.hold(user), credential, mode).await
    }

    async fn join(
        &self,
        mut held: Held,
        credential: &AuthCredential,
        mode: ExchangeMode,
    ) -> Result<UserCredential, FirebaseError> {
        let reply = self.exchange(credential, mode, Some(&mut held)).await?;
        self.take(&mut held, &reply).await?;
        Ok(credential_for(
            OperationType::Link,
            held.user,
            &reply,
            Some(credential),
        ))
    }

    pub(crate) async fn finish_factor(
        &self,
        pending: &PendingSignIn,
        tokens: JsonValue,
    ) -> Result<UserCredential, FirebaseError> {
        let proven = merged(pending.reply.clone(), tokens);
        let credential = pending.credential.as_ref();
        let Some(user) = &pending.user else {
            return self.finish_sign_in(&proven, credential, false).await;
        };
        let mut held = self.hold(user);
        self.take(&mut held, &proven).await?;
        Ok(credential_for(
            OperationType::Reauthenticate,
            held.user,
            &proven,
            credential,
        ))
    }

    pub(crate) async fn update_account(
        &self,
        user: &AuthUser,
        changes: JsonValue,
    ) -> Result<AuthUser, FirebaseError> {
        let mut held = self.hold(user);
        let body = merged(changes, json!({ "returnSecureToken": true }));
        let reply = self
            .user_post(&mut held, "v1", "accounts:update", body)
            .await?;
        self.take(&mut held, &reply).await?;
        Ok(held.user)
    }

    pub(crate) async fn take_tokens(
        &self,
        user: &AuthUser,
        reply: &JsonValue,
    ) -> Result<AuthUser, FirebaseError> {
        let mut held = self.hold(user);
        self.take(&mut held, reply).await?;
        Ok(held.user)
    }

    pub(crate) async fn post_as(
        &self,
        user: &AuthUser,
        version: &str,
        operation: &str,
        body: JsonValue,
    ) -> Result<JsonValue, FirebaseError> {
        self.user_post(&mut self.hold(user), version, operation, body)
            .await
    }

    async fn user_post(
        &self,
        held: &mut Held,
        version: &str,
        operation: &str,
        body: JsonValue,
    ) -> Result<JsonValue, FirebaseError> {
        let id_token = self.fresh_token(held, false).await?;
        let body = merged(body, json!({ "idToken": id_token }));
        let reply = self.post(version, operation, body).await;
        if let Err(error) = &reply
            && is_session_refused(&error.code)
        {
            self.lose(held);
        }
        reply
    }

    pub(crate) async fn post(
        &self,
        version: &str,
        operation: &str,
        mut body: JsonValue,
    ) -> Result<JsonValue, FirebaseError> {
        let tenant = match text_of(&body, "idToken") {
            Some(id_token) => firebase_claim(&id_token, "tenant"),
            None => self.tenant_id(),
        };
        if let Some(tenant) = tenant
            && !NAMED_BY_TOKEN.contains(&operation)
        {
            body["tenantId"] = json!(tenant);
        }
        let Some(action) = enterprise::action_of(operation, &body) else {
            return self.post_body(version, operation, &body).await;
        };
        let known = self.recaptcha_key();
        if let Some(key) = &known {
            enterprise::add_token(&mut body, key, &action).await?;
        }
        let reply = self.post_body(version, operation, &body).await;
        match reply {
            Err(error)
                if known.is_none()
                    && error.code == MISSING_RECAPTCHA_TOKEN
                    && enterprise::can_solve().await =>
            {
                let Some(key) = self.enterprise_config().await?.site_key else {
                    return Err(error);
                };
                enterprise::add_token(&mut body, &key, &action).await?;
                self.keep_recaptcha_key(Some(key));
                self.post_body(version, operation, &body).await
            }
            reply => reply,
        }
    }

    async fn post_body(
        &self,
        version: &str,
        operation: &str,
        body: &JsonValue,
    ) -> Result<JsonValue, FirebaseError> {
        let url = self.identity_url(version, operation);
        let request = HttpRequest::post(url, body.to_string().into_bytes())
            .header("Content-Type", "application/json");
        self.send(request).await
    }

    pub(crate) async fn get(
        &self,
        version: &str,
        operation: &str,
        query: &[(&str, &str)],
    ) -> Result<JsonValue, FirebaseError> {
        let mut url = self.identity_url(version, operation);
        for (name, value) in query {
            url.push_str(&format!("&{name}={}", form_encode(value)));
        }
        if let Some(tenant) = self.tenant_id() {
            url.push_str(&format!("&tenantId={}", form_encode(&tenant)));
        }
        self.send(HttpRequest::get(url)).await
    }

    fn identity_url(&self, version: &str, operation: &str) -> String {
        let base = self.service_url(FirebaseService::IdentityToolkit);
        let key = form_encode(&self.inner.app.options.api_key);
        format!("{base}/{version}/{operation}?key={key}")
    }

    fn service_url(&self, service: FirebaseService) -> String {
        self.inner.app.service_url(service, "")
    }

    async fn send(&self, mut request: HttpRequest) -> Result<JsonValue, FirebaseError> {
        let headers = self
            .inner
            .app
            .request_headers(RequestHeaderOptions::default())
            .await?;
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(language) = self.language_code() {
            request = request.header("X-Firebase-Locale", language);
        }
        let response = send(request).await?;
        if response.ok() {
            return parse_reply(&response.text());
        }
        let status = response.status();
        let wire = serde_json::from_str::<JsonValue>(&response.text())
            .ok()
            .and_then(|reply| text_of(reply.get("error")?, "message"));
        Err(match wire {
            Some(wire) => wire_error(status, &wire),
            None if status >= 500 => FirebaseError::new(
                INTERNAL_ERROR,
                format!("the auth server failed (HTTP {status})"),
            ),
            None => FirebaseError::new(
                REQUEST_FAILED,
                format!("the server replied {status} without an error message"),
            ),
        })
    }

    async fn exchange(
        &self,
        credential: &AuthCredential,
        mode: ExchangeMode,
        held: Option<&mut Held>,
    ) -> Result<JsonValue, FirebaseError> {
        let joins = matches!(mode, ExchangeMode::Link | ExchangeMode::Update);
        let mut user = None;
        let mut id_token = None;
        if let Some(held) = held {
            if joins {
                id_token = Some(self.fresh_token(held, false).await?);
            }
            user = Some(held.user.clone());
        }
        let Exchange { operation, body } = credential.exchange(mode, id_token)?;
        let reply = match self.post("v1", operation, body).await {
            Ok(reply) => reply,
            Err(error) => return Err(self.carrying(error, Some(credential.clone()), None)),
        };
        if text_of(&reply, "idToken").is_some() {
            return Ok(reply);
        }
        match self.refusal(&reply, credential, user.filter(|_| !joins)) {
            Some(error) => Err(error),
            None => Ok(reply),
        }
    }

    fn refusal(
        &self,
        reply: &JsonValue,
        credential: &AuthCredential,
        user: Option<AuthUser>,
    ) -> Option<FirebaseError> {
        if let Some(pending_credential) = text_of(reply, "mfaPendingCredential") {
            let error = FirebaseError::new(
                MULTI_FACTOR_AUTH_REQUIRED,
                "this account needs a second factor to sign in",
            );
            let pending = PendingSignIn {
                hints: factors_of(reply),
                pending_credential,
                reply: reply.clone(),
                credential: Some(credential.clone()),
                user,
            };
            return Some(self.carrying(error, Some(credential.clone()), Some(pending)));
        }
        let carried = || {
            OAuthCredential::of_reply(reply)
                .map(|made| AuthCredential::OAuth(made.keeping(Some(credential))))
                .or_else(|| Some(credential.clone()))
        };
        if let Some(wire) = text_of(reply, "errorMessage") {
            return Some(self.carrying(wire_error(400, &wire), carried(), None));
        }
        if reply.get("needConfirmation") == Some(&JsonValue::Bool(true)) {
            let error = FirebaseError::new(
                ACCOUNT_EXISTS_WITH_DIFFERENT_CREDENTIAL,
                "an account with that email signs in another way; sign in that way and link this credential",
            );
            return Some(self.carrying(error, carried(), None));
        }
        let temporary_proof = text_of(reply, "temporaryProof")?;
        let phone_number = text_of(reply, "phoneNumber")?;
        let proven = crate::credentials::PhoneAuthCredential {
            phone_number: Some(phone_number),
            temporary_proof: Some(temporary_proof),
            ..Default::default()
        };
        let error = FirebaseError::new(
            CREDENTIAL_ALREADY_IN_USE,
            "that phone number belongs to another account",
        );
        Some(self.carrying(error, Some(AuthCredential::Phone(proven)), None))
    }

    fn carrying(
        &self,
        error: FirebaseError,
        credential: Option<AuthCredential>,
        pending: Option<PendingSignIn>,
    ) -> FirebaseError {
        if error.code.starts_with("auth/") {
            *lock(&self.inner.refused) = Some(Refused {
                code: error.code.clone(),
                credential,
                pending,
            });
        }
        error
    }

    async fn finish_sign_in(
        &self,
        reply: &JsonValue,
        credential: Option<&AuthCredential>,
        is_anonymous: bool,
    ) -> Result<UserCredential, FirebaseError> {
        let mut held = Held {
            user: user_of(reply, is_anonymous)?,
            generation: None,
        };
        self.check_tenant(held.user.tenant_id.as_deref())?;
        self.describe(&mut held).await?;
        self.permit(Some(&held.user))?;
        self.show(Some(held.user.clone()));
        Ok(credential_for(
            OperationType::SignIn,
            held.user,
            reply,
            credential,
        ))
    }

    async fn take(&self, held: &mut Held, reply: &JsonValue) -> Result<(), FirebaseError> {
        if text_of(reply, "idToken").is_some() {
            let tokens = parse_session(reply, false)?;
            let uid = tokens
                .local_id
                .clone()
                .or_else(|| uid_from_id_token(&tokens.id_token));
            if uid.as_deref() != Some(held.user.uid.as_str()) {
                return Err(another_account());
            }
            self.update(held, |user| user.take_tokens(tokens));
        }
        self.describe(held).await
    }

    async fn describe(&self, held: &mut Held) -> Result<(), FirebaseError> {
        match self.lookup(held).await {
            Err(error) if is_session_refused(&error.code) => Err(error),
            Err(error) => {
                warn(&format!("the account could not be read: {}", error.code));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    async fn lookup(&self, held: &mut Held) -> Result<(), FirebaseError> {
        let reply = self
            .user_post(held, "v1", "accounts:lookup", json!({}))
            .await;
        if let Err(error) = &reply
            && error.code == USER_NOT_FOUND
        {
            self.lose(held);
        }
        let reply = reply?;
        let account = list_of(&reply, "users")
            .next()
            .ok_or_else(|| FirebaseError::new(INVALID_RESPONSE, "the reply names no account"))?;
        self.update(held, |user| user.take_account(account));
        Ok(())
    }

    fn signed_in(&self) -> Option<AuthUser> {
        self.inner.user.get_untracked()
    }

    fn generation(&self) -> u64 {
        self.inner.generation.load(Ordering::SeqCst)
    }

    fn hold(&self, user: &AuthUser) -> Held {
        match self.signed_in().filter(|current| current.uid == user.uid) {
            Some(current) => Held {
                user: current,
                generation: Some(self.generation()),
            },
            None => Held {
                user: user.clone(),
                generation: None,
            },
        }
    }

    fn holds_current(&self, held: &Held) -> bool {
        held.generation == Some(self.generation())
    }

    fn update(&self, held: &mut Held, change: impl FnOnce(&mut AuthUser)) {
        let current = self.holds_current(held);
        if current && let Some(user) = self.signed_in() {
            held.user = user;
        }
        change(&mut held.user);
        if current {
            self.announce(Some(held.user.clone()));
            self.save(Some(&held.user));
        }
    }

    fn lose(&self, held: &Held) {
        if self.holds_current(held) {
            self.show(None);
        }
    }

    fn show(&self, user: Option<AuthUser>) {
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        self.with_local(|local| local.retry = FIRST_RETRY);
        self.save(user.as_ref());
        self.announce(user);
    }

    fn announce(&self, user: Option<AuthUser>) {
        let token = user.as_ref().map(|user| user.id_token.clone());
        self.inner.user.set(user);
        self.schedule();
        let changed = self
            .with_local(|local| {
                let changed = local.notified_token != token;
                local.notified_token.clone_from(&token);
                changed
            })
            .unwrap_or(false);
        if changed && self.is_primary() {
            self.inner.app.notify_auth_token_changed(token.as_deref());
        }
        self.notify_observers();
    }

    fn save(&self, user: Option<&AuthUser>) {
        let key = store_key(self.name());
        match user {
            Some(user) => self.store().set(&key, encode(user)),
            None => self.store().remove(&key),
        }
    }

    fn store(&self) -> Arc<dyn KeyValueStore> {
        Arc::clone(&lock(&self.inner.store))
    }

    fn is_primary(&self) -> bool {
        auth_of(&self.inner.app).is_some_and(|auth| auth.inner.id == self.inner.id)
    }

    fn with_local<R>(&self, f: impl FnOnce(&mut Local) -> R) -> Option<R> {
        take_local(self.inner.id, |local| Some(f(local)))
    }

    fn observe(&self, watched: Watched, next: Listener) -> Subscription {
        let id = self.inner.id;
        let observer = self.with_local(|local| {
            local.next_id += 1;
            local.observers.push(Observer {
                id: local.next_id,
                watched,
                seen: None,
                next,
            });
            local.next_id
        });
        self.notify_observers();
        Subscription::new(move || {
            let removed = take_local(id, |local| {
                let index = local
                    .observers
                    .iter()
                    .position(|known| Some(known.id) == observer)?;
                Some(local.observers.remove(index))
            });
            drop(removed);
        })
    }

    fn notify_observers(&self) {
        let user = self.signed_in();
        let due: Vec<Listener> = self
            .with_local(|local| {
                local
                    .observers
                    .iter_mut()
                    .filter(|observer| {
                        let same = |seen: &Option<AuthUser>| {
                            observer.watched.same(seen.as_ref(), user.as_ref())
                        };
                        !observer.seen.as_ref().is_some_and(same)
                    })
                    .map(|observer| {
                        observer.seen = Some(user.clone());
                        Rc::clone(&observer.next)
                    })
                    .collect()
            })
            .unwrap_or_default();
        for next in due {
            next(user.as_ref());
        }
    }

    fn permit(&self, next: Option<&AuthUser>) -> Result<(), FirebaseError> {
        if self.signed_in().as_ref().map(|user| &user.uid) == next.map(|user| &user.uid) {
            return Ok(());
        }
        let blockers: Vec<(Permission, Option<Undo>)> = self
            .with_local(|local| {
                local
                    .blockers
                    .iter()
                    .map(|blocker| (Rc::clone(&blocker.callback), blocker.on_abort.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let mut passed: Vec<Option<Undo>> = Vec::new();
        for (callback, on_abort) in blockers {
            if callback(next).is_err() {
                for undo in passed.into_iter().rev().flatten() {
                    undo();
                }
                return Err(FirebaseError::new(
                    crate::error::LOGIN_BLOCKED,
                    "a before_auth_state_changed callback refused the change",
                ));
            }
            passed.push(on_abort);
        }
        Ok(())
    }

    fn check_tenant(&self, tenant_id: Option<&str>) -> Result<(), FirebaseError> {
        match self.tenant_id() {
            Some(tenant) if tenant_id != Some(tenant.as_str()) => Err(FirebaseError::new(
                TENANT_ID_MISMATCH,
                "that user belongs to another tenant",
            )),
            _ => Ok(()),
        }
    }

    async fn session_token(&self, force_refresh: bool) -> Result<Option<String>, FirebaseError> {
        match self.signed_in() {
            Some(user) => self.get_id_token(&user, force_refresh).await.map(Some),
            None => Ok(None),
        }
    }

    async fn fresh_token(
        &self,
        held: &mut Held,
        force_refresh: bool,
    ) -> Result<String, FirebaseError> {
        let due = force_refresh || now_ms() >= held.user.next_refresh_at_ms;
        if due && let Err(error) = self.refresh(held).await {
            let offline = error.code == NETWORK || error.code == TIMEOUT;
            if force_refresh || !offline || now_ms() >= held.user.expires_at_ms {
                return Err(error);
            }
        }
        Ok(held.user.id_token.clone())
    }

    async fn refresh(&self, held: &mut Held) -> Result<(), FirebaseError> {
        let Some(generation) = held.generation.filter(|_| self.holds_current(held)) else {
            return self.refresh_once(held).await;
        };
        let flying = self
            .with_local(|local| {
                local
                    .flight
                    .as_ref()
                    .filter(|flight| flight.generation == generation)
                    .and_then(|flight| flight.refresh.upgrade())
                    .filter(|refresh| refresh.peek().is_none())
            })
            .flatten();
        let refresh = flying.unwrap_or_else(|| self.start_refresh(held, generation));
        held.user = refresh.await?;
        Ok(())
    }

    fn start_refresh(&self, held: &Held, generation: u64) -> Shared<Refresh> {
        let auth = self.clone();
        let mut held = Held {
            user: held.user.clone(),
            generation: Some(generation),
        };
        let refresh = async move {
            auth.refresh_once(&mut held).await?;
            Ok(held.user)
        }
        .boxed_local()
        .shared();
        if let Some(weak) = refresh.downgrade() {
            self.with_local(|local| {
                local.flight = Some(Flight {
                    generation,
                    refresh: weak,
                });
            });
        }
        refresh
    }

    async fn refresh_once(&self, held: &mut Held) -> Result<(), FirebaseError> {
        let sent = held.user.refresh_token.clone();
        let base = self.service_url(FirebaseService::SecureToken);
        let key = form_encode(&self.inner.app.options.api_key);
        let request = HttpRequest::post(
            format!("{base}/v1/token?key={key}"),
            refresh_form_body(&sent).into_bytes(),
        )
        .header("Content-Type", "application/x-www-form-urlencoded");
        let reply = match self.send(request).await {
            Ok(reply) => reply,
            Err(error) => {
                if is_session_lost(&error.code) {
                    self.lose(held);
                }
                return Err(error);
            }
        };
        let replaced = self
            .signed_in()
            .filter(|user| self.holds_current(held) && user.refresh_token != sent);
        if let Some(user) = replaced {
            held.user = user;
            return Ok(());
        }
        let tokens = parse_session(&reply, true)?;
        self.with_local(|local| local.retry = FIRST_RETRY);
        self.update(held, |user| user.take_tokens(tokens));
        Ok(())
    }

    fn schedule(&self) {
        if try_os().is_none() {
            return;
        }
        if let Some(timer) = self.with_local(|local| local.timer.take()).flatten() {
            timer.cancel();
        }
        if let Some(user) = self.signed_in()
            && self.is_primary()
        {
            let delay = user.next_refresh_at_ms.saturating_sub(now_ms());
            self.wake_in(Duration::from_millis(delay));
        }
    }

    fn wake_in(&self, delay: Duration) {
        let weak = Arc::downgrade(&self.inner);
        let generation = self.generation();
        let timer = Owner::detached().run(|| {
            set_timeout(delay, move || {
                if let Some(inner) = weak.upgrade() {
                    Self { inner }.wake(generation);
                }
            })
        });
        self.with_local(|local| local.timer = Some(timer));
    }

    fn wake(&self, generation: u64) {
        drop(self.with_local(|local| local.timer.take()));
        let Some(user) = self.signed_in() else {
            return;
        };
        if generation != self.generation() || !self.is_primary() {
            return;
        }
        if now_ms() < user.next_refresh_at_ms {
            return self.schedule();
        }
        let auth = self.clone();
        Owner::detached().run(|| {
            spawn(async move {
                let failed = auth.refresh_now().await.is_err();
                if failed && generation == auth.generation() && auth.is_primary() {
                    let delay = auth.with_local(|local| {
                        let delay = local.retry;
                        local.retry = (delay * 2).min(LAST_RETRY);
                        delay
                    });
                    auth.wake_in(delay.unwrap_or(LAST_RETRY));
                }
            })
        });
    }

    pub(crate) fn resend_token(&self, phone_number: &str) -> Option<String> {
        lock(&self.inner.resend_tokens).get(phone_number).cloned()
    }

    pub(crate) fn keep_resend_token(&self, phone_number: &str, token: String) {
        lock(&self.inner.resend_tokens).insert(phone_number.to_owned(), token);
    }
}

fn take_local<R>(id: u64, f: impl FnOnce(&mut Local) -> Option<R>) -> Option<R> {
    LOCALS
        .try_with(|locals| locals.borrow_mut().get_mut(&id).and_then(f))
        .ok()
        .flatten()
}

fn warn(message: &str) {
    logging::log(LogLevel::Warn, "auth", message);
}

fn another_account() -> FirebaseError {
    FirebaseError::new(USER_MISMATCH, "that credential belongs to another account")
}

fn emulator_address(url: &str) -> Option<(String, u16)> {
    let address = url.strip_prefix("http://")?;
    let address = address.strip_suffix('/').unwrap_or(address);
    let (host, port) = address.rsplit_once(':')?;
    let name = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'));
    let plain = name.is_some() || !host.contains(':');
    let clean = !host.is_empty() && !host.contains(['/', '?', '#']);
    let digits = port.bytes().all(|byte| byte.is_ascii_digit());
    (plain && clean && digits).then_some((host.to_owned(), port.parse().ok()?))
}

fn user_of(reply: &JsonValue, is_anonymous: bool) -> Result<AuthUser, FirebaseError> {
    let tokens = parse_session(reply, false)?;
    let uid = tokens
        .local_id
        .clone()
        .or_else(|| uid_from_id_token(&tokens.id_token))
        .ok_or_else(|| {
            FirebaseError::new(
                INVALID_RESPONSE,
                "neither the reply nor the idToken names the user",
            )
        })?;
    let claimed = AuthUser::from_token(&tokens.id_token);
    let mut user = AuthUser {
        uid,
        is_anonymous,
        email: tokens.email.clone().or(claimed.email),
        display_name: text_of(reply, "displayName").or(claimed.display_name),
        photo_url: text_of(reply, "photoUrl").or(claimed.photo_url),
        phone_number: text_of(reply, "phoneNumber").or(claimed.phone_number),
        tenant_id: text_of(reply, "tenantId").or(claimed.tenant_id),
        email_verified: claimed.email_verified,
        ..AuthUser::default()
    };
    user.take_tokens(tokens);
    Ok(user)
}

fn credential_for(
    operation_type: OperationType,
    user: AuthUser,
    reply: &JsonValue,
    credential: Option<&AuthCredential>,
) -> UserCredential {
    let named = text_of(reply, "providerId");
    let signed_in_with = named
        .clone()
        .or_else(|| firebase_claim(&user.id_token, "sign_in_provider"));
    let phone = text_of(reply, "phoneNumber").map(|_| "phone".to_owned());
    let signed_up =
        text_of(reply, "kind").as_deref() == Some("identitytoolkit#SignupNewUserResponse");
    UserCredential {
        provider_id: named.or(phone),
        operation_type,
        additional_user_info: AdditionalUserInfo {
            is_new_user: signed_up || reply.get("isNewUser") == Some(&JsonValue::Bool(true)),
            provider_id: signed_in_with
                .filter(|provider| provider != "anonymous" && provider != "custom"),
            profile: text_of(reply, "rawUserInfo")
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .filter(JsonValue::is_object),
            username: text_of(reply, "screenName"),
        },
        credential: OAuthCredential::of_reply(reply)
            .map(|made| AuthCredential::OAuth(made.keeping(credential)))
            .or_else(|| credential.cloned()),
        user,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emulator_address_is_a_plain_http_host_and_port() {
        assert_eq!(
            emulator_address("http://127.0.0.1:19099/"),
            Some(("127.0.0.1".to_owned(), 19_099))
        );
        assert_eq!(
            emulator_address("http://[::1]:9099"),
            Some(("[::1]".to_owned(), 9099))
        );
        for bad in [
            "ftp://127.0.0.1:1",
            "http://host",
            "http://:1",
            "http://host:99999",
            "http://host:1/path",
        ] {
            assert_eq!(emulator_address(bad), None, "{bad}");
        }
    }
}
