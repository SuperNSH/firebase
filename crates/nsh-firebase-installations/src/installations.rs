use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use nsh_core::time::unix_ms;
use nsh_firebase_core::error::HOST_ERROR;
use nsh_firebase_core::{FirebaseApp, FirebaseError, FirebaseHost, send};
use serde_json::Value as JsonValue;

use crate::error::{REGISTER_IN_PROGRESS, reply_error};
use crate::fid::generate_fid;
use crate::store::{KeyValueStore, StoredInstallation, store_key};
use crate::wire::{self};

pub const TOKEN_EXPIRATION_BUFFER_MS: u64 = 60 * 60 * 1000;

struct RegisterGuard<'a> {
    flag: &'a AtomicBool,
}

impl<'a> RegisterGuard<'a> {
    fn acquire(flag: &'a AtomicBool) -> Result<Self, FirebaseError> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self { flag })
            .map_err(|_| {
                FirebaseError::new(
                    REGISTER_IN_PROGRESS,
                    "an installation registration is already in flight; wait for it",
                )
            })
    }
}

impl Drop for RegisterGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

#[derive(Debug, Clone)]
struct CachedToken {
    token: String,
    expires_at_ms: u64,
}

pub struct Installations {
    app: Arc<FirebaseApp>,
    store: Arc<dyn KeyValueStore>,
    host: Arc<dyn FirebaseHost>,
    stored: Mutex<Option<StoredInstallation>>,
    cached: Mutex<Option<CachedToken>>,
    registering: AtomicBool,
}

impl std::fmt::Debug for Installations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installations")
            .field("app", &self.app.name)
            .field("registered", &self.id().is_some())
            .finish_non_exhaustive()
    }
}

impl Installations {
    pub fn new(
        app: Arc<FirebaseApp>,
        store: Arc<dyn KeyValueStore>,
        host: Arc<dyn FirebaseHost>,
    ) -> Self {
        let installations = Self {
            app,
            store,
            host,
            stored: Mutex::new(None),
            cached: Mutex::new(None),
            registering: AtomicBool::new(false),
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
        *self.stored.lock().expect("stored lock") = stored;
    }

    pub fn id(&self) -> Option<String> {
        self.stored
            .lock()
            .expect("stored lock")
            .as_ref()
            .map(|stored| stored.fid.clone())
    }

    pub fn refresh_token(&self) -> Option<String> {
        self.stored
            .lock()
            .expect("stored lock")
            .as_ref()
            .map(|stored| stored.refresh_token.clone())
    }

    pub fn restore_ready(&self) -> bool {
        true
    }

    pub async fn get_id(&self) -> Result<String, FirebaseError> {
        if self.host.available() {
            return self.call_host(wire::GET_ID, "id", "an id").await;
        }
        match self.id() {
            Some(fid) => Ok(fid),
            None => Ok(self.register().await?.fid),
        }
    }

    pub async fn get_token(&self, force_refresh: bool) -> Result<String, FirebaseError> {
        if self.host.available() {
            return self.call_host(wire::GET_TOKEN, "token", "a token").await;
        }
        if self.id().is_none() {
            self.register().await?;
        }
        if !force_refresh
            && let Some(cached) = self.cached.lock().expect("cached lock").as_ref()
            && now_ms() + TOKEN_EXPIRATION_BUFFER_MS < cached.expires_at_ms
        {
            return Ok(cached.token.clone());
        }
        let stored = self.stored.lock().expect("stored lock").clone();
        let stored = stored.ok_or_else(|| {
            FirebaseError::new(
                crate::error::INVALID_RESPONSE,
                "the registration vanished mid-flight; register again",
            )
        })?;
        let request = wire::token_request(
            &self.app.options.project_id,
            &self.app.options.api_key,
            &self.app.options.app_id,
            &stored.fid,
            &stored.refresh_token,
        )?;
        let body = self.send_body("Generate Auth Token", request).await?;
        let auth = wire::parse_token_reply(&body)?;
        *self.cached.lock().expect("cached lock") = Some(CachedToken {
            token: auth.token.clone(),
            expires_at_ms: now_ms().saturating_add(auth.expires_in_ms),
        });
        Ok(auth.token)
    }

    pub fn token_due(&self) -> bool {
        match self.cached.lock().expect("cached lock").as_ref() {
            Some(cached) => now_ms() + TOKEN_EXPIRATION_BUFFER_MS >= cached.expires_at_ms,
            None => true,
        }
    }

    pub fn token_expires_at_ms(&self) -> Option<u64> {
        self.cached
            .lock()
            .expect("cached lock")
            .as_ref()
            .map(|cached| cached.expires_at_ms)
    }

    async fn register(&self) -> Result<StoredInstallation, FirebaseError> {
        let _guard = RegisterGuard::acquire(&self.registering)?;
        let fid = generate_fid();
        let request = wire::register_request(
            &self.app.options.project_id,
            &self.app.options.api_key,
            &self.app.options.app_id,
            &fid,
        )?;
        let body = self.send_body("Create Installation", request).await?;
        let (stored, auth) = wire::parse_register_reply(&body, &fid)?;
        self.store.set(&store_key(&self.app.name), stored.encode());
        *self.stored.lock().expect("stored lock") = Some(stored.clone());
        *self.cached.lock().expect("cached lock") = Some(CachedToken {
            token: auth.token,
            expires_at_ms: now_ms().saturating_add(auth.expires_in_ms),
        });
        Ok(stored)
    }

    async fn send_body(
        &self,
        request_name: &str,
        request: nsh_core::platform::HttpRequest,
    ) -> Result<String, FirebaseError> {
        let response = send(request).await?;
        let status = response.status();
        let body = response.text();
        if !response.ok() {
            return Err(reply_error(request_name, status, &body));
        }
        Ok(body)
    }

    async fn call_host(
        &self,
        name: &str,
        field: &str,
        noun: &str,
    ) -> Result<String, FirebaseError> {
        let reply = self.host.call(name, JsonValue::Null).await?;
        reply
            .get(field)
            .and_then(JsonValue::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                FirebaseError::new(HOST_ERROR, format!("`{name}` answered without {noun}"))
            })
    }
}

fn now_ms() -> u64 {
    unix_ms().max(0.0) as u64
}
