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
    FirebaseError, WireCall, call, call_within, default_host,
    error::{CANCELLED, TIMEOUT, UNAVAILABLE},
    is_native_supported, lock,
    logging::{LogLevel, log},
    random_bytes,
    wire_gen::{
        AuthAppleSignIn, AuthAppleSignInArgs, AuthAppleSignInReply, AuthGameCenter,
        AuthGameCenterReply, AuthGoogleSignIn, AuthGoogleSignInArgs, AuthGoogleSignInReply,
        AuthOpenSession, AuthOpenSessionArgs, AuthOpenSessionReply, AuthPlayGames,
        AuthPlayGamesArgs, AuthPlayGamesReply, AuthProviderSignIn, AuthProviderSignInArgs,
        AuthProviderSignInReply, AuthSecureDelete, AuthSecureDeleteArgs, AuthSecureGet,
        AuthSecureGetArgs, AuthSecureSet, AuthSecureSetArgs, AuthVerifyPhone, AuthVerifyPhoneArgs,
        AuthVerifyPhoneReply, Empty,
    },
};
use serde_json::json;
use tokio::sync::oneshot;

use crate::{
    auth::Auth,
    credentials::{AppleFullPersonName, AuthCredential},
    error::INVALID_ARGUMENT,
    providers::{
        AppleAuthProvider, FacebookAuthProvider, FederatedAuthProvider, GameCenterAuthProvider,
        GoogleAuthProvider, PlayGamesAuthProvider,
    },
    store::{KeyValueStore, MemoryStore, store_key},
    web::IdpResponse,
};

pub const SESSION_DEADLINE: Duration = Duration::from_millis(AuthOpenSession::TIMEOUT_MS);

static SESSION: Mutex<Option<(u64, oneshot::Sender<()>)>> = Mutex::new(None);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

pub async fn verify_phone(
    args: &AuthVerifyPhoneArgs,
) -> Result<AuthVerifyPhoneReply, FirebaseError> {
    let asked = args.timeout_ms.and_then(|ms| u64::try_from(ms).ok());
    let timeout = Duration::from_millis(asked.unwrap_or(0).max(AuthVerifyPhone::TIMEOUT_MS));
    call_within::<AuthVerifyPhone>(&*default_host(), args, timeout).await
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

pub async fn provider_sign_in(
    args: &AuthProviderSignInArgs,
) -> Result<AuthProviderSignInReply, FirebaseError> {
    let (_turn, replaced) = begin_session();
    let host = default_host();
    let session = call::<AuthProviderSignIn>(&*host, args);
    session_outcome(session, replaced, SESSION_DEADLINE).await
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

pub(crate) async fn signs_in_through_browser(provider: &FederatedAuthProvider) -> bool {
    match provider.provider_id() {
        AppleAuthProvider::PROVIDER_ID
        | FacebookAuthProvider::PROVIDER_ID
        | GameCenterAuthProvider::PROVIDER_ID
        | PlayGamesAuthProvider::PROVIDER_ID => return false,
        GoogleAuthProvider::PROVIDER_ID if is_native_supported(AuthGoogleSignIn::NAME).await => {
            return false;
        }
        _ => {}
    }
    is_native_supported(AuthProviderSignIn::NAME).await
}

pub(crate) async fn browser_credential(
    auth: &Auth,
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    let options = &auth.app().options;
    let scopes = provider.scopes();
    let parameters = provider.custom_parameters();
    let host = default_host();
    let args = AuthProviderSignInArgs {
        provider_id: provider.provider_id().to_owned(),
        api_key: options.api_key.clone(),
        auth_domain: auth.get_custom_auth_domain(),
        app_id: options.app_id.clone(),
        bundle_id: host
            .capabilities()
            .and_then(|capabilities| capabilities.application_id),
        scopes: (!scopes.is_empty()).then(|| scopes.to_vec()),
        custom_parameters: (!parameters.is_empty()).then(|| json!(parameters)),
        tenant_id: auth.tenant_id(),
        language_code: auth.language_code(),
        emulator: auth
            .emulator_config()
            .map(|emulator| format!("{}:{}", emulator.host, emulator.port)),
    };
    let reply = provider_sign_in(&args).await?;
    Ok(AuthCredential::Idp(IdpResponse {
        provider_id: args.provider_id,
        request_uri: reply.request_uri,
        session_id: reply.session_id,
    }))
}

fn apple_nonce() -> String {
    let mut bytes = [0_u8; 32];
    random_bytes(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn apple_name(reply: &AuthAppleSignInReply) -> Option<AppleFullPersonName> {
    let name = AppleFullPersonName {
        name_prefix: reply.name_prefix.clone(),
        given_name: reply.given_name.clone(),
        middle_name: reply.middle_name.clone(),
        family_name: reply.family_name.clone(),
        name_suffix: reply.name_suffix.clone(),
        nickname: reply.nickname.clone(),
    };
    if name != AppleFullPersonName::default() {
        return Some(name);
    }
    reply.full_name.clone().map(|full| AppleFullPersonName {
        given_name: Some(full),
        ..AppleFullPersonName::default()
    })
}

pub(crate) async fn provider_credential(
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    match provider.provider_id() {
        AppleAuthProvider::PROVIDER_ID => {
            if !is_native_supported(AuthAppleSignIn::NAME).await {
                return Err(not_supported(provider.provider_id()));
            }
            let scopes = provider.scopes();
            let nonce = apple_nonce();
            let args = AuthAppleSignInArgs {
                nonce: Some(nonce.clone()),
                scopes: (!scopes.is_empty()).then(|| scopes.to_vec()),
            };
            let reply = apple_sign_in(&args).await?;
            let full_name = apple_name(&reply);
            let mut credential =
                AppleAuthProvider::credential(&reply.id_token, Some(&nonce), full_name);
            credential.authorization_code = reply.authorization_code;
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
        FacebookAuthProvider::PROVIDER_ID => Err(not_supported(FacebookAuthProvider::PROVIDER_ID)),
        other => Err(cannot_show(other)),
    }
}

fn cannot_show(provider_id: &str) -> FirebaseError {
    FirebaseError::new(
        UNAVAILABLE,
        format!("this build cannot show the {provider_id} sign-in"),
    )
}

fn not_supported(provider_id: &str) -> FirebaseError {
    FirebaseError::new(
        UNAVAILABLE,
        format!(
            "{provider_id} sign-in is not supported here: Firebase's sign-in page does not serve it to native apps"
        ),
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

    static APPLE_ARGS: std::sync::Mutex<Option<JsonValue>> = std::sync::Mutex::new(None);

    impl FirebaseHost for Sheets {
        fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
            let reply: Result<JsonValue, FirebaseError> = match name {
                "firebase.auth.appleSignIn" => {
                    *APPLE_ARGS.lock().unwrap() = Some(args);
                    Ok(json!({
                        "idToken": "apple-id-token",
                        "authorizationCode": "apple-code",
                        "fullName": "Ada Lovelace",
                        "givenName": "Ada",
                        "familyName": "Lovelace",
                    }))
                }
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
        let nonce = apple.raw_nonce.clone().unwrap_or_default();
        assert_eq!(nonce.len(), 64, "the Apple sign-in carries no nonce");
        let asked = APPLE_ARGS.lock().unwrap().take().unwrap();
        assert_eq!(asked["nonce"], json!(nonce));
        assert_eq!(apple.to_json()["authorizationCode"], "apple-code");
        let name = apple.full_name.unwrap_or_default();
        assert_eq!(name.given_name.as_deref(), Some("Ada"));
        assert_eq!(name.family_name.as_deref(), Some("Lovelace"));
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
