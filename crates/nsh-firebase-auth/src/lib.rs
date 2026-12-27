pub mod action;
pub mod auth;
pub mod constants;
pub mod credentials;
mod enterprise;
pub mod error;
pub mod mfa;
pub mod modular;
pub mod native;
pub mod phone;
pub mod policy;
pub mod providers;
pub mod recaptcha;
pub mod settings;
pub mod store;
pub mod user;
pub mod web;
pub mod wire;

pub use crate::{
    action::{
        ActionCodeInfo, ActionCodeSettings, ActionCodeUrl, AndroidActionCodeSettings,
        parse_action_code_url,
    },
    auth::{
        AdditionalUserInfo, Auth, EmulatorConfig, REFRESH_MARGIN_MS, UserCredential, get_auth,
        initialize_auth,
    },
    constants::{
        ActionCodeOperation, FactorId, OperationType, PhoneAuthState, provider_id, sign_in_method,
    },
    credentials::{
        AppleFullPersonName, AuthCredential, Credential, EmailAuthCredential,
        GameCenterAuthCredential, OAuthCredential, PhoneAuthCredential, ToAuthCredential,
    },
    mfa::{
        MultiFactorAssertion, MultiFactorInfo, MultiFactorResolver, MultiFactorSession,
        MultiFactorUser, PhoneMultiFactorGenerator, TotpMultiFactorGenerator, TotpSecret,
    },
    modular::ProfileUpdate,
    phone::{ApplicationVerifier, ConfirmationResult, PhoneAuthSnapshot, VerifyPhoneOptions},
    policy::{PasswordPolicy, PasswordStrengthOptions, PasswordValidationStatus},
    providers::{
        AppleAuthProvider, EmailAuthProvider, FacebookAuthProvider, FederatedAuthProvider,
        GameCenterAuthProvider, GithubAuthProvider, GoogleAuthProvider, MicrosoftAuthProvider,
        OAuthProvider, OidcAuthProvider, PhoneAuthProvider, PlayGamesAuthProvider,
        SamlAuthProvider, TwitterAuthProvider, YahooAuthProvider,
    },
    recaptcha::{RecaptchaChallenge, RecaptchaOptions, RecaptchaVerifier, recaptcha_view},
    settings::AuthSettings,
    store::{EngineStore, KeyValueStore, MemoryStore},
    user::{AuthUser, IdTokenResult, UserInfo, UserMetadata},
};
pub use nsh_firebase_core::SDK_VERSION;
