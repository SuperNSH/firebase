use std::fmt;

use nsh_firebase_core::{FirebaseError, wire_gen::AuthGameCenterReply};
use serde_json::{Value as JsonValue, json};

use crate::{
    error::{
        INVALID_ARGUMENT, INVALID_CREDENTIAL, MISSING_VERIFICATION_CODE, MISSING_VERIFICATION_ID,
    },
    web::IdpResponse,
    wire::{claims_of, form_encode, merged, text_of},
};

const IDP_REQUEST_URI: &str = "http://localhost";

#[derive(Clone, PartialEq, Eq)]
pub enum Credential {
    Password { email: String, password: String },
    CustomToken(String),
    IdToken(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExchangeMode {
    SignIn,
    Link,
    Reauthenticate,
    Update,
}

pub(crate) struct Exchange {
    pub operation: &'static str,
    pub body: JsonValue,
}

#[derive(Clone, PartialEq, Eq)]
pub enum AuthCredential {
    Email(EmailAuthCredential),
    OAuth(OAuthCredential),
    Phone(PhoneAuthCredential),
    GameCenter(GameCenterAuthCredential),
    CustomToken(String),
    Idp(IdpResponse),
}

#[derive(Clone, PartialEq, Eq)]
pub struct EmailAuthCredential {
    pub email: String,
    pub password: String,
    pub sign_in_method: String,
    pub tenant_id: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct AppleFullPersonName {
    pub name_prefix: Option<String>,
    pub given_name: Option<String>,
    pub middle_name: Option<String>,
    pub family_name: Option<String>,
    pub name_suffix: Option<String>,
    pub nickname: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct OAuthCredential {
    pub provider_id: String,
    pub id_token: Option<String>,
    pub access_token: Option<String>,
    pub raw_nonce: Option<String>,
    pub secret: Option<String>,
    pub server_auth_code: Option<String>,
    pub pending_token: Option<String>,
    pub full_name: Option<AppleFullPersonName>,
    pub authorization_code: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct PhoneAuthCredential {
    pub verification_id: String,
    pub verification_code: String,
    pub phone_number: Option<String>,
    pub temporary_proof: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct GameCenterAuthCredential {
    pub player_id: String,
    pub team_player_id: Option<String>,
    pub game_player_id: Option<String>,
    pub public_key_url: String,
    pub signature: String,
    pub salt: String,
    pub timestamp: i64,
    pub display_name: Option<String>,
}

impl From<AuthGameCenterReply> for GameCenterAuthCredential {
    fn from(reply: AuthGameCenterReply) -> Self {
        Self {
            player_id: reply.player_id,
            team_player_id: reply.team_player_id,
            game_player_id: reply.game_player_id,
            public_key_url: reply.public_key_url,
            signature: reply.signature,
            salt: reply.salt,
            timestamp: reply.timestamp,
            display_name: reply.display_name,
        }
    }
}

macro_rules! opaque_debug {
    ($($name:ident),+ $(,)?) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )+};
}

opaque_debug!(
    Credential,
    AuthCredential,
    EmailAuthCredential,
    AppleFullPersonName,
    OAuthCredential,
    PhoneAuthCredential,
    GameCenterAuthCredential,
);

pub trait ToAuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError>;
}

impl ToAuthCredential for AuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(self.clone())
    }
}

impl ToAuthCredential for EmailAuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(AuthCredential::Email(self.clone()))
    }
}

impl ToAuthCredential for OAuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(AuthCredential::OAuth(self.clone()))
    }
}

impl ToAuthCredential for PhoneAuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(AuthCredential::Phone(self.clone()))
    }
}

impl ToAuthCredential for GameCenterAuthCredential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(AuthCredential::GameCenter(self.clone()))
    }
}

impl ToAuthCredential for Credential {
    fn to_auth_credential(&self) -> Result<AuthCredential, FirebaseError> {
        Ok(match self {
            Self::Password { email, password } => {
                AuthCredential::Email(EmailAuthCredential::password(email, password))
            }
            Self::CustomToken(token) => {
                require_text(token, "token")?;
                AuthCredential::CustomToken(token.clone())
            }
            Self::IdToken(id_token) => {
                require_text(id_token, "idToken")?;
                AuthCredential::OAuth(OAuthCredential {
                    provider_id: provider_of_issuer(id_token)?.to_owned(),
                    id_token: Some(id_token.clone()),
                    ..OAuthCredential::default()
                })
            }
        })
    }
}

fn provider_of_issuer(id_token: &str) -> Result<&'static str, FirebaseError> {
    let issuer = claims_of(id_token)
        .and_then(|claims| text_of(&claims, "iss"))
        .unwrap_or_default();
    match issuer.as_str() {
        "accounts.google.com" | "https://accounts.google.com" => Ok("google.com"),
        "https://appleid.apple.com" => Ok("apple.com"),
        "https://facebook.com" | "https://www.facebook.com" => Ok("facebook.com"),
        _ => Err(FirebaseError::new(
            INVALID_CREDENTIAL,
            "the ID token names no known provider; use an OAuthCredential with its provider_id",
        )),
    }
}

impl AuthCredential {
    pub fn provider_id(&self) -> &str {
        match self {
            Self::Email(_) => "password",
            Self::OAuth(credential) => &credential.provider_id,
            Self::Phone(_) => "phone",
            Self::GameCenter(_) => "gc.apple.com",
            Self::CustomToken(_) => "custom",
            Self::Idp(response) => &response.provider_id,
        }
    }

    pub fn sign_in_method(&self) -> &str {
        match self {
            Self::Email(credential) => &credential.sign_in_method,
            _ => self.provider_id(),
        }
    }

    pub(crate) fn exchange(
        &self,
        mode: ExchangeMode,
        id_token: Option<String>,
    ) -> Result<Exchange, FirebaseError> {
        let (operation, body) = match self {
            Self::Email(credential) => credential.exchange(mode)?,
            Self::OAuth(credential) => ("accounts:signInWithIdp", credential.exchange(mode)?),
            Self::Phone(credential) => {
                ("accounts:signInWithPhoneNumber", credential.exchange(mode)?)
            }
            Self::GameCenter(credential) => {
                ("accounts:signInWithGameCenter", credential.exchange())
            }
            Self::CustomToken(token) => {
                ("accounts:signInWithCustomToken", json!({ "token": token }))
            }
            Self::Idp(response) => (
                "accounts:signInWithIdp",
                response.body(mode == ExchangeMode::Reauthenticate),
            ),
        };
        let mut body = merged(body, json!({ "returnSecureToken": true }));
        if let Some(id_token) = id_token {
            body["idToken"] = json!(id_token);
        }
        Ok(Exchange { operation, body })
    }
}

impl EmailAuthCredential {
    pub(crate) fn password(email: &str, password: &str) -> Self {
        Self {
            email: email.to_owned(),
            password: password.to_owned(),
            sign_in_method: "password".to_owned(),
            tenant_id: None,
        }
    }

    pub(crate) fn is_link(&self) -> bool {
        self.sign_in_method == "emailLink"
    }

    fn exchange(&self, mode: ExchangeMode) -> Result<(&'static str, JsonValue), FirebaseError> {
        let Self {
            email, password, ..
        } = self;
        require_text(email, "email")?;
        require_text(password, "password")?;
        if self.is_link() {
            let body = json!({ "email": email, "oobCode": password });
            return Ok(("accounts:signInWithEmailLink", body));
        }
        let operation = if mode == ExchangeMode::Link {
            "accounts:signUp"
        } else {
            "accounts:signInWithPassword"
        };
        Ok((operation, json!({ "email": email, "password": password })))
    }

    pub fn to_json(&self) -> JsonValue {
        json!({
            "providerId": "password",
            "signInMethod": self.sign_in_method,
            "email": self.email,
            "password": self.password,
            "tenantId": self.tenant_id,
        })
    }

    pub fn from_json(json: &JsonValue) -> Option<Self> {
        let sign_in_method = text_of(json, "signInMethod")
            .filter(|method| matches!(method.as_str(), "password" | "emailLink"))?;
        Some(Self {
            email: text_of(json, "email")?,
            password: text_of(json, "password")?,
            sign_in_method,
            tenant_id: text_of(json, "tenantId"),
        })
    }
}

impl OAuthCredential {
    fn exchange(&self, mode: ExchangeMode) -> Result<JsonValue, FirebaseError> {
        let mut body = json!({ "requestUri": IDP_REQUEST_URI, "returnIdpCredential": true });
        match &self.pending_token {
            Some(token) => body["pendingToken"] = json!(token),
            None => body["postBody"] = json!(self.post_body()?),
        }
        if mode == ExchangeMode::Reauthenticate {
            body["autoCreate"] = json!(false);
        }
        Ok(body)
    }

    fn post_body(&self) -> Result<String, FirebaseError> {
        if self.id_token.is_none() && self.access_token.is_none() && self.server_auth_code.is_none()
        {
            return Err(FirebaseError::new(
                INVALID_CREDENTIAL,
                format!("the {} credential holds no token", self.provider_id),
            ));
        }
        let name = self
            .full_name
            .as_ref()
            .filter(|_| self.provider_id == "apple.com")
            .and_then(AppleFullPersonName::posted);
        let fields = [
            ("id_token", self.id_token.as_deref()),
            ("access_token", self.access_token.as_deref()),
            ("nonce", self.raw_nonce.as_deref()),
            ("oauth_token_secret", self.secret.as_deref()),
            ("code", self.server_auth_code.as_deref()),
            ("providerId", Some(self.provider_id.as_str())),
            ("user", name.as_deref()),
        ];
        let pairs: Vec<String> = fields
            .into_iter()
            .filter_map(|(key, value)| Some(format!("{key}={}", form_encode(value?))))
            .collect();
        Ok(pairs.join("&"))
    }

    pub(crate) fn keeping(mut self, sent: Option<&AuthCredential>) -> Self {
        if let Some(AuthCredential::OAuth(sent)) = sent {
            self.authorization_code.clone_from(&sent.authorization_code);
        }
        self
    }

    pub(crate) fn of_reply(reply: &JsonValue) -> Option<Self> {
        let credential = Self {
            provider_id: text_of(reply, "providerId")?,
            id_token: text_of(reply, "oauthIdToken"),
            access_token: text_of(reply, "oauthAccessToken"),
            pending_token: text_of(reply, "pendingToken"),
            raw_nonce: text_of(reply, "nonce"),
            secret: text_of(reply, "oauthTokenSecret"),
            ..Self::default()
        };
        let proven = credential.id_token.is_some()
            || credential.access_token.is_some()
            || credential.pending_token.is_some();
        proven.then_some(credential)
    }

    pub fn to_json(&self) -> JsonValue {
        json!({
            "providerId": self.provider_id,
            "signInMethod": self.provider_id,
            "idToken": self.id_token,
            "accessToken": self.access_token,
            "rawNonce": self.raw_nonce,
            "secret": self.secret,
            "serverAuthCode": self.server_auth_code,
            "pendingToken": self.pending_token,
            "authorizationCode": self.authorization_code,
        })
    }

    pub fn from_json(json: &JsonValue) -> Option<Self> {
        Some(Self {
            provider_id: text_of(json, "providerId")?,
            id_token: text_of(json, "idToken"),
            access_token: text_of(json, "accessToken"),
            raw_nonce: text_of(json, "rawNonce").or_else(|| text_of(json, "nonce")),
            secret: text_of(json, "secret"),
            server_auth_code: text_of(json, "serverAuthCode"),
            pending_token: text_of(json, "pendingToken"),
            full_name: None,
            authorization_code: text_of(json, "authorizationCode"),
        })
    }
}

impl AppleFullPersonName {
    fn posted(&self) -> Option<String> {
        let joined = |parts: &[&Option<String>]| {
            let parts: Vec<&str> = parts
                .iter()
                .filter_map(|part| part.as_deref().map(str::trim))
                .filter(|part| !part.is_empty())
                .collect();
            parts.join(" ")
        };
        let first = joined(&[&self.name_prefix, &self.given_name, &self.middle_name]);
        let last = joined(&[&self.family_name, &self.name_suffix]);
        if first.is_empty() && last.is_empty() {
            return None;
        }
        Some(json!({ "name": { "firstName": first, "lastName": last } }).to_string())
    }
}

impl PhoneAuthCredential {
    pub(crate) fn proof(&self) -> Result<JsonValue, FirebaseError> {
        if let (Some(proof), Some(number)) = (&self.temporary_proof, &self.phone_number) {
            return Ok(json!({ "temporaryProof": proof, "phoneNumber": number }));
        }
        if self.verification_id.is_empty() {
            return Err(FirebaseError::new(
                MISSING_VERIFICATION_ID,
                "the verification id is empty",
            ));
        }
        if self.verification_code.is_empty() {
            return Err(FirebaseError::new(
                MISSING_VERIFICATION_CODE,
                "the verification code is empty",
            ));
        }
        Ok(json!({ "sessionInfo": self.verification_id, "code": self.verification_code }))
    }

    fn exchange(&self, mode: ExchangeMode) -> Result<JsonValue, FirebaseError> {
        let mut body = self.proof()?;
        let operation = match mode {
            ExchangeMode::SignIn => None,
            ExchangeMode::Link => Some("LINK"),
            ExchangeMode::Reauthenticate => Some("REAUTH"),
            ExchangeMode::Update => Some("UPDATE"),
        };
        if let Some(operation) = operation {
            body["operation"] = json!(operation);
        }
        Ok(body)
    }

    pub fn to_json(&self) -> JsonValue {
        json!({
            "providerId": "phone",
            "signInMethod": "phone",
            "verificationId": self.verification_id,
            "verificationCode": self.verification_code,
            "phoneNumber": self.phone_number,
            "temporaryProof": self.temporary_proof,
        })
    }

    pub fn from_json(json: &JsonValue) -> Option<Self> {
        let verification_id = text_of(json, "verificationId");
        let verification_code = text_of(json, "verificationCode");
        let phone_number = text_of(json, "phoneNumber");
        let temporary_proof = text_of(json, "temporaryProof");
        let proven = phone_number.is_some() && temporary_proof.is_some();
        if !proven && (verification_id.is_none() || verification_code.is_none()) {
            return None;
        }
        Some(Self {
            verification_id: verification_id.unwrap_or_default(),
            verification_code: verification_code.unwrap_or_default(),
            phone_number,
            temporary_proof,
        })
    }
}

impl GameCenterAuthCredential {
    fn exchange(&self) -> JsonValue {
        let mut body = json!({
            "playerId": self.player_id,
            "publicKeyUrl": self.public_key_url,
            "signature": self.signature,
            "salt": self.salt,
            "timestamp": self.timestamp.to_string(),
        });
        let optional = [
            ("teamPlayerId", &self.team_player_id),
            ("gamePlayerId", &self.game_player_id),
            ("displayName", &self.display_name),
        ];
        for (name, value) in optional {
            if let Some(value) = value {
                body[name] = json!(value);
            }
        }
        body
    }
}

pub(crate) fn require_text(value: &str, what: &str) -> Result<(), FirebaseError> {
    if value.trim().is_empty() {
        Err(FirebaseError::new(
            INVALID_ARGUMENT,
            format!("{what} is empty"),
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{AppleAuthProvider, GoogleAuthProvider, TwitterAuthProvider};

    fn posted(credential: &AuthCredential, mode: ExchangeMode) -> JsonValue {
        credential
            .exchange(mode, None)
            .expect("a usable credential")
            .body
    }

    fn refused(credential: &AuthCredential) -> String {
        credential
            .exchange(ExchangeMode::SignIn, None)
            .err()
            .expect("an unusable credential")
            .code
    }

    #[test]
    fn empty_arguments_are_rejected_before_any_request() {
        for (email, password) in [("", "p"), ("e@x.test", "   ")] {
            let credential = EmailAuthCredential::password(email, password);
            assert_eq!(
                refused(&AuthCredential::Email(credential)),
                INVALID_ARGUMENT
            );
        }
        let bare = OAuthCredential {
            provider_id: "google.com".to_owned(),
            ..OAuthCredential::default()
        };
        assert_eq!(refused(&AuthCredential::OAuth(bare)), INVALID_CREDENTIAL);
        let phone = PhoneAuthCredential::default();
        assert_eq!(
            refused(&AuthCredential::Phone(phone)),
            MISSING_VERIFICATION_ID
        );
    }

    #[test]
    fn an_identity_provider_credential_posts_its_form() {
        let google = GoogleAuthProvider::credential(Some("a token"), None);
        let body = posted(&AuthCredential::OAuth(google), ExchangeMode::SignIn);
        assert_eq!(body["postBody"], "id_token=a%20token&providerId=google.com");
        assert_eq!(body["returnIdpCredential"], true);

        let twitter = TwitterAuthProvider::credential("token", "secret");
        let body = posted(
            &AuthCredential::OAuth(twitter),
            ExchangeMode::Reauthenticate,
        );
        assert_eq!(
            body["postBody"],
            "access_token=token&oauth_token_secret=secret&providerId=twitter.com"
        );
        assert_eq!(body["autoCreate"], false);

        let name = AppleFullPersonName {
            given_name: Some("Ada".to_owned()),
            family_name: Some("Lovelace".to_owned()),
            ..AppleFullPersonName::default()
        };
        let apple = AppleAuthProvider::credential("token", Some("nonce"), Some(name));
        let body = posted(&AuthCredential::OAuth(apple), ExchangeMode::SignIn);
        let form = body["postBody"].as_str().unwrap();
        assert!(form.starts_with("id_token=token&nonce=nonce&providerId=apple.com&user=%7B"));
    }

    #[test]
    fn credentials_survive_their_json() {
        let email = EmailAuthCredential::password("e@x.test", "secret");
        assert_eq!(
            EmailAuthCredential::from_json(&email.to_json()),
            Some(email)
        );
        let oauth = TwitterAuthProvider::credential("token", "secret");
        assert_eq!(OAuthCredential::from_json(&oauth.to_json()), Some(oauth));
        let phone = PhoneAuthCredential {
            verification_id: "id".to_owned(),
            verification_code: "123456".to_owned(),
            ..PhoneAuthCredential::default()
        };
        assert_eq!(
            PhoneAuthCredential::from_json(&phone.to_json()),
            Some(phone)
        );
        assert_eq!(PhoneAuthCredential::from_json(&json!({})), None);
    }

    #[test]
    fn debug_output_of_a_credential_holds_no_secret() {
        let credentials = [
            format!("{:?}", EmailAuthCredential::password("e@x.test", "secret")),
            format!("{:?}", TwitterAuthProvider::credential("secret", "secret")),
            format!("{:?}", Credential::CustomToken("secret".to_owned())),
            format!("{:?}", AuthCredential::CustomToken("secret".to_owned())),
        ];
        for text in credentials {
            assert!(!text.contains("secret"), "{text}");
        }
    }
}
