#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationType {
    SignIn,
    Link,
    Reauthenticate,
}

impl OperationType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignIn => "signIn",
            Self::Link => "link",
            Self::Reauthenticate => "reauthenticate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorId {
    Phone,
    Totp,
}

impl FactorId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Totp => "totp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionCodeOperation {
    EmailSignin,
    PasswordReset,
    RecoverEmail,
    RevertSecondFactorAddition,
    VerifyAndChangeEmail,
    VerifyEmail,
}

impl ActionCodeOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EmailSignin => "EMAIL_SIGNIN",
            Self::PasswordReset => "PASSWORD_RESET",
            Self::RecoverEmail => "RECOVER_EMAIL",
            Self::RevertSecondFactorAddition => "REVERT_SECOND_FACTOR_ADDITION",
            Self::VerifyAndChangeEmail => "VERIFY_AND_CHANGE_EMAIL",
            Self::VerifyEmail => "VERIFY_EMAIL",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        [
            Self::EmailSignin,
            Self::PasswordReset,
            Self::RecoverEmail,
            Self::RevertSecondFactorAddition,
            Self::VerifyAndChangeEmail,
            Self::VerifyEmail,
        ]
        .into_iter()
        .find(|operation| operation.as_str() == name)
    }

    pub(crate) fn of_mode(mode: &str) -> Option<Self> {
        match mode {
            "recoverEmail" => Some(Self::RecoverEmail),
            "resetPassword" => Some(Self::PasswordReset),
            "signIn" => Some(Self::EmailSignin),
            "verifyEmail" => Some(Self::VerifyEmail),
            "verifyAndChangeEmail" => Some(Self::VerifyAndChangeEmail),
            "revertSecondFactorAddition" => Some(Self::RevertSecondFactorAddition),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneAuthState {
    CodeSent,
    AutoVerifyTimeout,
    AutoVerified,
    Error,
}

impl PhoneAuthState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CodeSent => "sent",
            Self::AutoVerifyTimeout => "timeout",
            Self::AutoVerified => "verified",
            Self::Error => "error",
        }
    }
}

pub mod provider_id {
    pub const FACEBOOK: &str = "facebook.com";
    pub const GITHUB: &str = "github.com";
    pub const GOOGLE: &str = "google.com";
    pub const PASSWORD: &str = "password";
    pub const PHONE: &str = "phone";
    pub const TWITTER: &str = "twitter.com";
}

pub mod sign_in_method {
    pub const EMAIL_LINK: &str = "emailLink";
    pub const EMAIL_PASSWORD: &str = "password";
    pub const FACEBOOK: &str = "facebook.com";
    pub const GITHUB: &str = "github.com";
    pub const GOOGLE: &str = "google.com";
    pub const PHONE: &str = "phone";
    pub const TWITTER: &str = "twitter.com";
}
