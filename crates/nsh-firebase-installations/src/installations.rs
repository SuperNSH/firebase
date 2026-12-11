use std::future::Future;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use nsh_core::element::HttpResponse;
use nsh_core::platform::HttpRequest;
use nsh_core::time::unix_ms;
use nsh_firebase_core::app::DEFAULT_APP;
use nsh_firebase_core::error::{HOST_ERROR, UNAVAILABLE};
use nsh_firebase_core::wire_gen::{
    Empty, InstallationsDelete, InstallationsDeleteArgs, InstallationsGetId,
    InstallationsGetIdArgs, InstallationsGetIdReply, InstallationsGetToken,
    InstallationsGetTokenArgs, InstallationsGetTokenReply,
};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, FirebaseHost, RequestHeaderOptions, Subscription, WireCall, call,
    call_or, default_host, is_native_supported, send,
};
use serde_json::{Value as JsonValue, json};

use crate::error::{DELETE_PENDING_REGISTRATION, INVALID_RESPONSE, reply_error};
use crate::fid::generate_fid;
use crate::listeners;
use crate::store::{EngineStore, KeyValueStore, StoredInstallation, store_key};
use crate::sync::lock;
use crate::wire;

pub const TOKEN_EXPIRATION_BUFFER_MS: u64 = 60 * 60 * 1000;

const GONE_STATUSES: [u16; 2] = [401, 404];

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static KNOWN: Mutex<Vec<Arc<Installations>>> = Mutex::new(Vec::new());

struct Flight<T> {
    gate: tokio::sync::Mutex<()>,
    landed: Mutex<(u64, Option<Result<T, FirebaseError>>)>,
}

impl<T: Clone> Flight<T> {
    fn new() -> Self {
        Self {
            gate: tokio::sync::Mutex::new(()),
            landed: Mutex::new((0, None)),
        }
    }

    fn is_up(&self) -> bool {
        self.gate.try_lock().is_err()
    }

    async fn share(
        &self,
        work: impl Future<Output = Result<T, FirebaseError>>,
    ) -> Result<T, FirebaseError> {
        let asked = lock(&self.landed).0;
        let _held = self.gate.lock().await;
        {
            let landed = lock(&self.landed);
            if landed.0 != asked
                && let Some(result) = &landed.1
            {
                return result.clone();
            }
        }
        let result = work.await;
        *lock(&self.landed) = (asked + 1, Some(result.clone()));
        result
    }
}

#[derive(Debug, Clone)]
struct CachedToken {
    token: String,
    expires_at_ms: u64,
}

pub struct Installations {
    id: u64,
    app: Arc<FirebaseApp>,
    store: Arc<dyn KeyValueStore>,
    host: Option<Arc<dyn FirebaseHost>>,
    stored: Mutex<Option<StoredInstallation>>,
    cached: Mutex<Option<CachedToken>>,
    registration: Flight<StoredInstallation>,
    minting: Flight<String>,
}

impl std::fmt::Debug for Installations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installations")
            .field("app", &self.app.name)
            .field("registered", &self.id().is_some())
            .finish_non_exhaustive()
    }
}

pub fn get_installations(app: &Arc<FirebaseApp>) -> Arc<Installations> {
    let mut known = lock(&KNOWN);
    known.retain(|installations| !installations.app.is_deleted());
    if let Some(installations) = known
        .iter()
        .find(|installations| Arc::ptr_eq(&installations.app, app))
    {
        return Arc::clone(installations);
    }
    let installations = Arc::new(Installations::build(
        Arc::clone(app),
        Arc::new(EngineStore),
        None,
    ));
    known.push(Arc::clone(&installations));
    installations
}

impl Installations {
    pub fn new(
        app: Arc<FirebaseApp>,
        store: Arc<dyn KeyValueStore>,
        host: Arc<dyn FirebaseHost>,
    ) -> Self {
        Self::build(app, store, Some(host))
    }

    fn build(
        app: Arc<FirebaseApp>,
        store: Arc<dyn KeyValueStore>,
        host: Option<Arc<dyn FirebaseHost>>,
    ) -> Self {
        let installations = Self {
            id: NEXT_ID.fetch_add(1, Ordering::SeqCst),
            app,
            store,
            host,
            stored: Mutex::new(None),
            cached: Mutex::new(None),
            registration: Flight::new(),
            minting: Flight::new(),
        };
        installations.restore();
        installations
    }

    pub fn restore(&self) {
        let stored = self
            .store
            .get(&store_key(&self.app.name))
            .as_deref()
            .and_then(StoredInstallation::decode);
        *lock(&self.stored) = stored;
    }

    pub fn id(&self) -> Option<String> {
        lock(&self.stored).as_ref().map(|stored| stored.fid.clone())
    }

    pub fn refresh_token(&self) -> Option<String> {
        lock(&self.stored)
            .as_ref()
            .map(|stored| stored.refresh_token.clone())
    }

    pub fn restore_ready(&self) -> bool {
        true
    }

    pub async fn get_id(&self) -> Result<String, FirebaseError> {
        let args = InstallationsGetIdArgs { app: self.scope() };
        let pure = || async {
            let id = self.registered().await?.fid;
            Ok::<_, FirebaseError>(InstallationsGetIdReply { id })
        };
        match self.explicit_host() {
            Some(host) => {
                let reply = host.call(wire::GET_ID, arguments(&args)).await?;
                field(wire::GET_ID, &reply, "id", "an id")
            }
            None if self.host.is_some() => Ok(pure().await?.id),
            None => {
                let reply = call_or::<InstallationsGetId, _>(&args, pure).await?;
                field(wire::GET_ID, &json!({ "id": reply.id }), "id", "an id")
            }
        }
    }

    pub async fn get_token(&self, force_refresh: bool) -> Result<String, FirebaseError> {
        let args = InstallationsGetTokenArgs {
            app: self.scope(),
            force_refresh: force_refresh.then_some(true),
        };
        let pure = || async {
            Ok::<_, FirebaseError>(InstallationsGetTokenReply {
                token: self.local_token(force_refresh).await?,
                expires_at_ms: None,
            })
        };
        match self.explicit_host() {
            Some(host) => {
                let reply = host.call(wire::GET_TOKEN, arguments(&args)).await?;
                field(wire::GET_TOKEN, &reply, "token", "a token")
            }
            None if self.host.is_some() => Ok(pure().await?.token),
            None => {
                let reply = call_or::<InstallationsGetToken, _>(&args, pure).await?;
                let reply = json!({ "token": reply.token });
                field(wire::GET_TOKEN, &reply, "token", "a token")
            }
        }
    }

    pub async fn delete(&self) -> Result<(), FirebaseError> {
        let args = InstallationsDeleteArgs { app: self.scope() };
        let pure = || async {
            self.delete_local().await?;
            Ok::<_, FirebaseError>(Empty::default())
        };
        match self.explicit_host() {
            Some(host) => call::<InstallationsDelete>(host.as_ref(), &args).await?,
            None if self.host.is_some() => pure().await?,
            None => call_or::<InstallationsDelete, _>(&args, pure).await?,
        };
        Ok(())
    }

    pub fn on_id_change(&self, listener: impl Fn(&str) + 'static) -> Subscription {
        let listener: Rc<dyn Fn(&str)> = Rc::new(listener);
        let local = listeners::add(self.id, Rc::clone(&listener));
        let host = self.host.clone().unwrap_or_else(default_host);
        let app = self.app.name.clone();
        let native = host.on(
            wire::ID_CHANGED,
            Rc::new(move |payload: &JsonValue| {
                let text = |name: &str| payload.get(name).and_then(JsonValue::as_str);
                if text("app") == Some(app.as_str())
                    && let Some(id) = text("id")
                {
                    listener(id);
                }
            }),
        );
        Subscription::new(move || drop((local, native)))
    }

    pub fn token_due(&self) -> bool {
        match lock(&self.cached).as_ref() {
            Some(cached) => now_ms() + TOKEN_EXPIRATION_BUFFER_MS >= cached.expires_at_ms,
            None => true,
        }
    }

    pub fn token_expires_at_ms(&self) -> Option<u64> {
        lock(&self.cached)
            .as_ref()
            .map(|cached| cached.expires_at_ms)
    }

    fn scope(&self) -> Option<String> {
        (self.app.name != DEFAULT_APP).then(|| self.app.name.clone())
    }

    fn explicit_host(&self) -> Option<&Arc<dyn FirebaseHost>> {
        self.host.as_ref().filter(|host| host.available())
    }

    async fn host_owns_the_id(&self) -> bool {
        if self.host.is_some() || !is_native_supported(InstallationsGetId::NAME).await {
            return false;
        }
        let args = InstallationsGetIdArgs { app: self.scope() };
        let pure = || async { Ok(InstallationsGetIdReply::default()) };
        call_or::<InstallationsGetId, _>(&args, pure)
            .await
            .map_or(true, |reply| !reply.id.is_empty())
    }

    async fn registered(&self) -> Result<StoredInstallation, FirebaseError> {
        let known = lock(&self.stored).clone();
        match known {
            Some(stored) => Ok(stored),
            None => self.registration.share(self.register()).await,
        }
    }

    async fn register(&self) -> Result<StoredInstallation, FirebaseError> {
        let options = &self.app.options;
        let fid = generate_fid();
        let request =
            wire::register_request(&options.project_id, &options.api_key, &options.app_id, &fid)?;
        let response = self.send(request).await?;
        let body = body_of("Create Installation", &response)?;
        let (stored, auth) = wire::parse_register_reply(&body, &fid)?;
        self.store.set(&store_key(&self.app.name), stored.encode());
        *lock(&self.stored) = Some(stored.clone());
        *lock(&self.cached) = Some(cached(&auth));
        listeners::announce(self.id, &stored.fid);
        Ok(stored)
    }

    async fn local_token(&self, force_refresh: bool) -> Result<String, FirebaseError> {
        let stored = self.registered().await?;
        if !force_refresh && let Some(token) = self.fresh_token() {
            return Ok(token);
        }
        self.minting.share(self.mint(stored)).await
    }

    fn fresh_token(&self) -> Option<String> {
        lock(&self.cached)
            .as_ref()
            .filter(|cached| now_ms() + TOKEN_EXPIRATION_BUFFER_MS < cached.expires_at_ms)
            .map(|cached| cached.token.clone())
    }

    async fn mint(&self, stored: StoredInstallation) -> Result<String, FirebaseError> {
        let options = &self.app.options;
        let request = wire::token_request(
            &options.project_id,
            &options.api_key,
            &options.app_id,
            &stored.fid,
            &stored.refresh_token,
        )?;
        let response = self.send(request).await?;
        if GONE_STATUSES.contains(&response.status()) {
            self.forget(&stored);
            self.registered().await?;
            return self.fresh_token().ok_or_else(|| {
                FirebaseError::new(INVALID_RESPONSE, "the new installation has no usable token")
            });
        }
        let auth = wire::parse_token_reply(&body_of("Generate Auth Token", &response)?)?;
        if lock(&self.stored).as_ref() == Some(&stored) {
            *lock(&self.cached) = Some(cached(&auth));
        }
        Ok(auth.token)
    }

    async fn delete_local(&self) -> Result<(), FirebaseError> {
        if self.host_owns_the_id().await {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "this host cannot delete its installation",
            ));
        }
        if self.registration.is_up() {
            return Err(FirebaseError::new(
                DELETE_PENDING_REGISTRATION,
                "an installation that is still registering cannot be deleted",
            ));
        }
        let Some(stored) = lock(&self.stored).clone() else {
            return Ok(());
        };
        let options = &self.app.options;
        let request = wire::delete_request(
            &options.project_id,
            &options.api_key,
            &options.app_id,
            &stored.fid,
            &stored.refresh_token,
        )?;
        let response = self.send(request).await?;
        if !GONE_STATUSES.contains(&response.status()) {
            body_of("Delete Installation", &response)?;
        }
        self.forget(&stored);
        Ok(())
    }

    fn forget(&self, stored: &StoredInstallation) {
        {
            let mut current = lock(&self.stored);
            if current.as_ref() != Some(stored) {
                return;
            }
            *current = None;
        }
        *lock(&self.cached) = None;
        self.store.remove(&store_key(&self.app.name));
    }

    async fn send(&self, mut request: HttpRequest) -> Result<HttpResponse, FirebaseError> {
        let headers = self
            .app
            .request_headers(RequestHeaderOptions::default())
            .await?;
        request.headers.extend(
            headers
                .into_iter()
                .filter(|(name, _)| name != "X-Firebase-AppCheck"),
        );
        let response = send(request.clone()).await?;
        if response.status() >= 500 {
            return send(request).await;
        }
        Ok(response)
    }
}

fn arguments(args: &impl serde::Serialize) -> JsonValue {
    serde_json::to_value(args).unwrap_or_else(|_| json!({}))
}

fn field(name: &str, reply: &JsonValue, key: &str, noun: &str) -> Result<String, FirebaseError> {
    reply
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| FirebaseError::new(HOST_ERROR, format!("`{name}` answered without {noun}")))
}

fn body_of(request_name: &str, response: &HttpResponse) -> Result<String, FirebaseError> {
    let body = response.text();
    if response.ok() {
        Ok(body)
    } else {
        Err(reply_error(request_name, response.status(), &body))
    }
}

fn cached(auth: &wire::AuthToken) -> CachedToken {
    CachedToken {
        token: auth.token.clone(),
        expires_at_ms: now_ms().saturating_add(auth.expires_in_ms),
    }
}

fn now_ms() -> u64 {
    unix_ms().max(0.0) as u64
}
