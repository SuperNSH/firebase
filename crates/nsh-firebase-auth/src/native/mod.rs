use std::{
    future::Future,
    pin::pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::future::{Either, LocalBoxFuture, select};
use nsh_core::prelude::{spawn, timer, try_os};
use nsh_firebase_core::{
    FirebaseError, WireCall, call, default_host,
    error::{CANCELLED, TIMEOUT, UNAVAILABLE},
    is_native_supported, lock,
    logging::{LogLevel, log},
    wire_gen::{
        AuthAppleSignIn, AuthAppleSignInArgs, AuthAppleSignInReply, AuthGameCenter,
        AuthGameCenterReply, AuthGoogleSignIn, AuthGoogleSignInArgs, AuthGoogleSignInReply,
        AuthOpenSession, AuthOpenSessionArgs, AuthOpenSessionReply, AuthPlayGames,
        AuthPlayGamesArgs, AuthPlayGamesReply, AuthSecureDelete, AuthSecureDeleteArgs,
        AuthSecureGet, AuthSecureGetArgs, AuthSecureSet, AuthSecureSetArgs, AuthVerifyPhone,
        AuthVerifyPhoneArgs, AuthVerifyPhoneReply, Empty,
    },
};
use tokio::sync::oneshot;

use crate::{
    credentials::{AppleFullPersonName, AuthCredential},
    error::INVALID_ARGUMENT,
    providers::{
        AppleAuthProvider, FederatedAuthProvider, GameCenterAuthProvider, GoogleAuthProvider,
        PlayGamesAuthProvider,
    },
    store::{KeyValueStore, MemoryStore, store_key},
};

pub const SESSION_DEADLINE: Duration = Duration::from_millis(AuthOpenSession::TIMEOUT_MS);

static SESSION: Mutex<Option<(u64, oneshot::Sender<()>)>> = Mutex::new(None);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

pub async fn verify_phone(
    args: &AuthVerifyPhoneArgs,
) -> Result<AuthVerifyPhoneReply, FirebaseError> {
    call::<AuthVerifyPhone>(&*default_host(), args).await
}

pub async fn apple_sign_in(
    args: &AuthAppleSignInArgs,
) -> Result<AuthAppleSignInReply, FirebaseError> {
    call::<AuthAppleSignIn>(&*default_host(), args).await
}

pub async fn google_sign_in(
    args: &AuthGoogleSignInArgs,
) -> Result<AuthGoogleSignInReply, FirebaseError> {
    call::<AuthGoogleSignIn>(&*default_host(), args).await
}

pub async fn game_center_sign_in() -> Result<AuthGameCenterReply, FirebaseError> {
    call::<AuthGameCenter>(&*default_host(), &Empty {}).await
}

pub async fn play_games_sign_in(
    args: &AuthPlayGamesArgs,
) -> Result<AuthPlayGamesReply, FirebaseError> {
    call::<AuthPlayGames>(&*default_host(), args).await
}

pub async fn open_session(
    args: &AuthOpenSessionArgs,
) -> Result<AuthOpenSessionReply, FirebaseError> {
    open_session_within(args, SESSION_DEADLINE).await
}

pub async fn open_session_within(
    args: &AuthOpenSessionArgs,
    deadline: Duration,
) -> Result<AuthOpenSessionReply, FirebaseError> {
    let deadline = if deadline.is_zero() {
        SESSION_DEADLINE
    } else {
        deadline
    };
    let (_turn, replaced) = begin_session();
    let host = default_host();
    session_outcome(call::<AuthOpenSession>(&*host, args), replaced, deadline).await
}

struct SessionTurn(u64);

impl Drop for SessionTurn {
    fn drop(&mut self) {
        let mut current = lock(&SESSION);
        if current.as_ref().is_some_and(|(id, _)| *id == self.0) {
            *current = None;
        }
    }
}

fn begin_session() -> (SessionTurn, oneshot::Receiver<()>) {
    let id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    let (replace, replaced) = oneshot::channel();
    let earlier = lock(&SESSION).replace((id, replace));
    if let Some((_, earlier)) = earlier {
        let _ = earlier.send(());
    }
    (SessionTurn(id), replaced)
}

async fn session_outcome<T>(
    work: impl Future<Output = Result<T, FirebaseError>>,
    replaced: oneshot::Receiver<()>,
    deadline: Duration,
) -> Result<T, FirebaseError> {
    let work = pin!(work);
    let delay = pin!(timer(deadline));
    match select(work, select(replaced, delay)).await {
        Either::Left((reply, _)) => reply,
        Either::Right((Either::Left(_), _)) => Err(FirebaseError::new(
            CANCELLED,
            "a newer sign-in session replaced this one",
        )),
        Either::Right((Either::Right(_), _)) => Err(FirebaseError::new(
            TIMEOUT,
            format!(
                "the sign-in session ended after {} ms",
                deadline.as_millis()
            ),
        )),
    }
}

pub async fn secure_get(key: &str) -> Result<Option<String>, FirebaseError> {
    get_in(key, None).await
}

pub async fn secure_set(key: &str, value: &str) -> Result<(), FirebaseError> {
    set_in(key, value, None).await
}

pub async fn secure_delete(key: &str) -> Result<(), FirebaseError> {
    delete_in(key, None).await
}

async fn get_in(key: &str, access_group: Option<String>) -> Result<Option<String>, FirebaseError> {
    let args = AuthSecureGetArgs {
        key: key.to_owned(),
        access_group,
    };
    Ok(call::<AuthSecureGet>(&*default_host(), &args).await?.value)
}

async fn set_in(key: &str, value: &str, access_group: Option<String>) -> Result<(), FirebaseError> {
    let args = AuthSecureSetArgs {
        key: key.to_owned(),
        value: value.to_owned(),
        access_group,
    };
    call::<AuthSecureSet>(&*default_host(), &args).await?;
    Ok(())
}

async fn delete_in(key: &str, access_group: Option<String>) -> Result<(), FirebaseError> {
    let args = AuthSecureDeleteArgs {
        key: key.to_owned(),
        access_group,
    };
    call::<AuthSecureDelete>(&*default_host(), &args).await?;
    Ok(())
}

pub struct SecureStore {
    cache: MemoryStore,
    memory_only: AtomicBool,
    group: Mutex<Option<String>>,
}

impl SecureStore {
    pub async fn load(app_name: &str) -> Self {
        let key = store_key(app_name);
        let store = Self {
            cache: MemoryStore::new(),
            memory_only: AtomicBool::new(false),
            group: Mutex::new(None),
        };
        match secure_get(&key).await {
            Ok(Some(value)) => store.cache.set(&key, value),
            Ok(None) => {}
            Err(error) => store.refused(&error),
        }
        store
    }

    pub fn is_memory_only(&self) -> bool {
        self.memory_only.load(Ordering::Relaxed)
    }

    fn refused(&self, error: &FirebaseError) {
        if error.code == UNAVAILABLE && !self.memory_only.swap(true, Ordering::Relaxed) {
            log(
                LogLevel::Warn,
                "auth",
                "no keyring here; sessions stay in memory",
            );
        }
    }

    fn persist(&self, key: &str, value: Option<String>) {
        if self.is_memory_only() || try_os().is_none() {
            return;
        }
        let key = key.to_owned();
        let group = lock(&self.group).clone();
        spawn(async move {
            let stored = match value {
                Some(value) => set_in(&key, &value, group).await,
                None => delete_in(&key, group).await,
            };
            if let Err(error) = stored {
                log(
                    LogLevel::Warn,
                    "auth",
                    &format!("the session was not stored securely: {}", error.code),
                );
            }
        });
    }
}

impl KeyValueStore for SecureStore {
    fn get(&self, key: &str) -> Option<String> {
        self.cache.get(key)
    }

    fn set(&self, key: &str, value: String) {
        self.cache.set(key, value.clone());
        self.persist(key, Some(value));
    }

    fn remove(&self, key: &str) {
        self.cache.remove(key);
        self.persist(key, None);
    }

    fn use_access_group<'a>(
        &'a self,
        group: Option<&'a str>,
        key: &'a str,
    ) -> LocalBoxFuture<'a, Result<(), FirebaseError>> {
        Box::pin(async move {
            if self.is_memory_only() {
                return Err(FirebaseError::new(
                    UNAVAILABLE,
                    "sessions are only in memory here",
                ));
            }
            let group = group.map(str::to_owned);
            let kept = get_in(key, group.clone()).await?;
            *lock(&self.group) = group;
            match kept {
                Some(value) => self.cache.set(key, value),
                None => self.cache.remove(key),
            }
            Ok(())
        })
    }
}

async fn server_client_id(
    provider: &FederatedAuthProvider,
    call: &str,
) -> Result<String, FirebaseError> {
    if !is_native_supported(call).await {
        return Err(cannot_show(provider.provider_id()));
    }
    provider
        .custom_parameters()
        .get("client_id")
        .filter(|id| !id.is_empty())
        .cloned()
        .ok_or_else(|| {
            FirebaseError::new(
                INVALID_ARGUMENT,
                format!(
                    "the {} sign-in needs the client_id custom parameter",
                    provider.provider_id()
                ),
            )
        })
}

pub(crate) async fn provider_credential(
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    match provider.provider_id() {
        AppleAuthProvider::PROVIDER_ID => {
            let scopes = provider.scopes();
            let args = AuthAppleSignInArgs {
                nonce: None,
                scopes: (!scopes.is_empty()).then(|| scopes.to_vec()),
            };
            let reply = apple_sign_in(&args).await?;
            let full_name = reply.full_name.map(|name| AppleFullPersonName {
                given_name: Some(name),
                ..AppleFullPersonName::default()
            });
            let credential = AppleAuthProvider::credential(&reply.id_token, None, full_name);
            Ok(AuthCredential::OAuth(credential))
        }
        GameCenterAuthProvider::PROVIDER_ID => {
            let signature = game_center_sign_in().await?;
            let credential = GameCenterAuthProvider::credential(signature);
            Ok(AuthCredential::GameCenter(credential))
        }
        GoogleAuthProvider::PROVIDER_ID => {
            let args = AuthGoogleSignInArgs {
                server_client_id: server_client_id(provider, AuthGoogleSignIn::NAME).await?,
                nonce: None,
            };
            let reply = google_sign_in(&args).await?;
            let credential = GoogleAuthProvider::credential(Some(&reply.id_token), None);
            Ok(AuthCredential::OAuth(credential))
        }
        PlayGamesAuthProvider::PROVIDER_ID => {
            let args = AuthPlayGamesArgs {
                server_client_id: server_client_id(provider, AuthPlayGames::NAME).await?,
            };
            let reply = play_games_sign_in(&args).await?;
            let credential = PlayGamesAuthProvider::credential(&reply.server_auth_code);
            Ok(AuthCredential::OAuth(credential))
        }
        other => Err(cannot_show(other)),
    }
}

fn cannot_show(provider_id: &str) -> FirebaseError {
    FirebaseError::new(
        UNAVAILABLE,
        format!("this build cannot show the {provider_id} sign-in"),
    )
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, future::ready, sync::Arc};

    use nsh_firebase_core::{Capabilities, FirebaseHost, host::HostCallFuture, set_default_host};
    use serde_json::{Value as JsonValue, json};

    use super::*;
    use crate::credentials::OAuthCredential;

    struct Sheets;

    impl FirebaseHost for Sheets {
        fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
            let reply: Result<JsonValue, FirebaseError> = match name {
                "firebase.auth.appleSignIn" => Ok(json!({
                    "idToken": "apple-id-token",
                    "fullName": "Ada Lovelace",
                })),
                "firebase.auth.googleSignIn" => Ok(json!({ "idToken": "google-id-token" })),
                "firebase.auth.playGames" => Ok(json!({ "serverAuthCode": "fake-code" })),
                _ => Err(FirebaseError::new(UNAVAILABLE, "no sheet")),
            };
            Box::pin(ready(reply))
        }

        fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            Ok(())
        }

        fn capabilities(&self) -> Option<Capabilities> {
            Some(Capabilities {
                features: vec!["auth-ui".to_owned()],
                configured: true,
                ..Capabilities::default()
            })
        }
    }

    async fn oauth(provider: &FederatedAuthProvider) -> OAuthCredential {
        match provider_credential(provider).await {
            Ok(AuthCredential::OAuth(credential)) => credential,
            _ => panic!("{} gave no OAuth credential", provider.provider_id()),
        }
    }

    async fn refusal(provider: &FederatedAuthProvider) -> String {
        provider_credential(provider)
            .await
            .err()
            .map(|error| error.code)
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn native_sheets_become_provider_credentials() {
        let _turn = super::access_group_tests::HOST_TURN.lock().await;
        set_default_host(None);
        let hostless = refusal(&GoogleAuthProvider::provider()).await;
        assert_eq!(hostless, UNAVAILABLE);
        set_default_host(Some(Arc::new(Sheets) as Arc<dyn FirebaseHost>));
        let apple = oauth(&AppleAuthProvider::provider()).await;
        assert_eq!(apple.id_token.as_deref(), Some("apple-id-token"));
        let name = apple.full_name.and_then(|name| name.given_name);
        assert_eq!(name.as_deref(), Some("Ada Lovelace"));
        let client = BTreeMap::from([("client_id".to_owned(), "fake-web-client".to_owned())]);
        let google = GoogleAuthProvider::provider().set_custom_parameters(client.clone());
        let google = oauth(&google).await;
        assert_eq!(google.id_token.as_deref(), Some("google-id-token"));
        let games = PlayGamesAuthProvider::provider().set_custom_parameters(client);
        let games = oauth(&games).await;
        assert_eq!(games.server_auth_code.as_deref(), Some("fake-code"));
        let unnamed = refusal(&GoogleAuthProvider::provider()).await;
        assert_eq!(unnamed, INVALID_ARGUMENT);
        let other = refusal(&FederatedAuthProvider::new("github.com")).await;
        assert_eq!(other, UNAVAILABLE);
        set_default_host(None);
    }
}

#[cfg(test)]
mod access_group_tests {
    use std::{future::ready, sync::Arc};

    use nsh_firebase_core::{Capabilities, FirebaseHost, host::HostCallFuture, set_default_host};
    use serde_json::{Value as JsonValue, json};

    use super::*;

    struct Keychain;

    pub static HOST_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    impl FirebaseHost for Keychain {
        fn call(&self, _name: &str, args: JsonValue) -> HostCallFuture {
            let reply = match args["accessGroup"].as_str() {
                Some("TEAM.shared") => Ok(json!({ "value": "shared session" })),
                Some(_) => Err(FirebaseError::new(UNAVAILABLE, "no entitlement")),
                None => Ok(json!({ "value": "own session" })),
            };
            Box::pin(ready(reply))
        }

        fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            Ok(())
        }

        fn capabilities(&self) -> Option<Capabilities> {
            Some(Capabilities {
                features: vec!["secure-store".to_owned()],
                ..Capabilities::default()
            })
        }
    }

    #[tokio::test]
    async fn an_access_group_reads_the_session_shared_in_it() {
        let _turn = HOST_TURN.lock().await;
        set_default_host(Some(Arc::new(Keychain)));
        let store = SecureStore::load("app").await;
        let key = store_key("app");
        assert_eq!(store.get(&key).as_deref(), Some("own session"));
        store
            .use_access_group(Some("TEAM.shared"), &key)
            .await
            .unwrap();
        assert_eq!(store.get(&key).as_deref(), Some("shared session"));
        let refused = store.use_access_group(Some("TEAM.other"), &key).await;
        assert_eq!(refused.unwrap_err().code, UNAVAILABLE);
        assert_eq!(store.get(&key).as_deref(), Some("shared session"));
        set_default_host(None);
    }
}
