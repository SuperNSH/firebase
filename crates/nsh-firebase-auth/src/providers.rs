use std::collections::BTreeMap;

use nsh_firebase_core::FirebaseError;

use crate::{
    action::ActionCodeUrl,
    credentials::{
        AppleFullPersonName, EmailAuthCredential, GameCenterAuthCredential, OAuthCredential,
        PhoneAuthCredential,
    },
    error::{INVALID_ARGUMENT, INVALID_PROVIDER_ID},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FederatedAuthProvider {
    provider_id: String,
    scopes: Vec<String>,
    custom_parameters: BTreeMap<String, String>,
}

pub type OAuthProvider = FederatedAuthProvider;

impl FederatedAuthProvider {
    pub fn new(provider_id: &str) -> Self {
        Self {
            provider_id: provider_id.to_owned(),
            scopes: Vec::new(),
            custom_parameters: BTreeMap::new(),
        }
    }

    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    pub fn add_scope(mut self, scope: &str) -> Self {
        if !self.scopes.iter().any(|known| known == scope) {
            self.scopes.push(scope.to_owned());
        }
        self
    }

    pub fn scopes(&self) -> &[String] {
        &self.scopes
    }

    pub fn set_custom_parameters(mut self, parameters: BTreeMap<String, String>) -> Self {
        self.custom_parameters = parameters;
        self
    }

    pub fn custom_parameters(&self) -> &BTreeMap<String, String> {
        &self.custom_parameters
    }
}

macro_rules! providers {
    ($($name:ident = $id:literal),+ $(,)?) => {$(
        pub struct $name;

        impl $name {
            pub const PROVIDER_ID: &'static str = $id;

            pub fn provider() -> FederatedAuthProvider {
                FederatedAuthProvider::new($id)
            }
        }
    )+};
}

providers!(
    AppleAuthProvider = "apple.com",
    FacebookAuthProvider = "facebook.com",
    GameCenterAuthProvider = "gc.apple.com",
    GithubAuthProvider = "github.com",
    GoogleAuthProvider = "google.com",
    MicrosoftAuthProvider = "microsoft.com",
    PlayGamesAuthProvider = "playgames.google.com",
    TwitterAuthProvider = "twitter.com",
    YahooAuthProvider = "yahoo.com",
);

fn oauth(provider_id: &str) -> OAuthCredential {
    OAuthCredential {
        provider_id: provider_id.to_owned(),
        ..OAuthCredential::default()
    }
}

fn with_access_token(provider_id: &str, access_token: &str) -> OAuthCredential {
    OAuthCredential {
        access_token: Some(access_token.to_owned()),
        ..oauth(provider_id)
    }
}

impl AppleAuthProvider {
    pub fn credential(
        id_token: &str,
        raw_nonce: Option<&str>,
        full_name: Option<AppleFullPersonName>,
    ) -> OAuthCredential {
        OAuthCredential {
            id_token: Some(id_token.to_owned()),
            raw_nonce: raw_nonce.map(str::to_owned),
            full_name,
            ..oauth(Self::PROVIDER_ID)
        }
    }
}

impl FacebookAuthProvider {
    pub fn credential(access_token: &str) -> OAuthCredential {
        with_access_token(Self::PROVIDER_ID, access_token)
    }

    pub fn limited_login_credential(id_token: &str, raw_nonce: &str) -> OAuthCredential {
        OAuthCredential {
            id_token: Some(id_token.to_owned()),
            raw_nonce: Some(raw_nonce.to_owned()),
            ..oauth(Self::PROVIDER_ID)
        }
    }
}

impl GameCenterAuthProvider {
    pub fn credential(signature: impl Into<GameCenterAuthCredential>) -> GameCenterAuthCredential {
        signature.into()
    }
}

impl GithubAuthProvider {
    pub fn credential(access_token: &str) -> OAuthCredential {
        with_access_token(Self::PROVIDER_ID, access_token)
    }
}

impl GoogleAuthProvider {
    pub fn credential(id_token: Option<&str>, access_token: Option<&str>) -> OAuthCredential {
        OAuthCredential {
            id_token: id_token.map(str::to_owned),
            access_token: access_token.map(str::to_owned),
            ..oauth(Self::PROVIDER_ID)
        }
    }
}

impl PlayGamesAuthProvider {
    pub fn credential(server_auth_code: &str) -> OAuthCredential {
        OAuthCredential {
            server_auth_code: Some(server_auth_code.to_owned()),
            ..oauth(Self::PROVIDER_ID)
        }
    }
}

impl TwitterAuthProvider {
    pub fn credential(token: &str, secret: &str) -> OAuthCredential {
        OAuthCredential {
            secret: Some(secret.to_owned()),
            ..with_access_token(Self::PROVIDER_ID, token)
        }
    }
}

impl YahooAuthProvider {
    pub fn credential(access_token: &str) -> OAuthCredential {
        with_access_token(Self::PROVIDER_ID, access_token)
    }
}

pub struct SamlAuthProvider;

impl SamlAuthProvider {
    pub fn provider(provider_id: &str) -> Result<FederatedAuthProvider, FirebaseError> {
        if !provider_id.starts_with("saml.") {
            return Err(FirebaseError::new(
                INVALID_PROVIDER_ID,
                "a SAML provider id starts with saml.",
            ));
        }
        Ok(FederatedAuthProvider::new(provider_id))
    }
}

pub struct OidcAuthProvider;

impl OidcAuthProvider {
    pub const PROVIDER_ID: &'static str = "oidc.";

    pub fn credential(
        oidc_suffix: &str,
        id_token: &str,
        access_token: Option<&str>,
    ) -> OAuthCredential {
        OAuthCredential {
            id_token: Some(id_token.to_owned()),
            access_token: access_token.map(str::to_owned),
            ..oauth(&format!("oidc.{oidc_suffix}"))
        }
    }
}

pub struct EmailAuthProvider;

impl EmailAuthProvider {
    pub const PROVIDER_ID: &'static str = "password";
    pub const EMAIL_PASSWORD_SIGN_IN_METHOD: &'static str = "password";
    pub const EMAIL_LINK_SIGN_IN_METHOD: &'static str = "emailLink";

    pub fn credential(email: &str, password: &str) -> EmailAuthCredential {
        EmailAuthCredential::password(email, password)
    }

    pub fn credential_with_link(
        email: &str,
        email_link: &str,
    ) -> Result<EmailAuthCredential, FirebaseError> {
        let link = ActionCodeUrl::parse_link(email_link).ok_or_else(|| {
            FirebaseError::new(INVALID_ARGUMENT, "that is not an email sign-in link")
        })?;
        Ok(EmailAuthCredential {
            email: email.to_owned(),
            password: link.code,
            sign_in_method: Self::EMAIL_LINK_SIGN_IN_METHOD.to_owned(),
            tenant_id: link.tenant_id,
        })
    }
}

pub struct PhoneAuthProvider;

impl PhoneAuthProvider {
    pub const PROVIDER_ID: &'static str = "phone";
    pub const PHONE_SIGN_IN_METHOD: &'static str = "phone";

    pub fn credential(verification_id: &str, verification_code: &str) -> PhoneAuthCredential {
        PhoneAuthCredential {
            verification_id: verification_id.to_owned(),
            verification_code: verification_code.to_owned(),
            ..PhoneAuthCredential::default()
        }
    }
}
