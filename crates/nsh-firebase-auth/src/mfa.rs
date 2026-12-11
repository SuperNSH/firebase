use std::fmt;

use nsh_core::prelude::open_url;
use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    auth::{Auth, UserCredential},
    constants::FactorId,
    credentials::{AuthCredential, PhoneAuthCredential},
    error::{INVALID_MULTI_FACTOR_SESSION, INVALID_RESPONSE, MISSING_MULTI_FACTOR_INFO},
    user::AuthUser,
    wire::{form_encode, list_of, text_of},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiFactorInfo {
    pub uid: String,
    pub display_name: Option<String>,
    pub enrollment_time: String,
    pub factor_id: FactorId,
    pub phone_number: Option<String>,
}

pub(crate) fn factor_of(info: &JsonValue) -> Option<MultiFactorInfo> {
    let phone_number = text_of(info, "phoneInfo");
    let factor_id = match phone_number {
        Some(_) => FactorId::Phone,
        None => info.get("totpInfo").map(|_| FactorId::Totp)?,
    };
    Some(MultiFactorInfo {
        uid: text_of(info, "mfaEnrollmentId")?,
        display_name: text_of(info, "displayName"),
        enrollment_time: text_of(info, "enrolledAt").unwrap_or_default(),
        factor_id,
        phone_number,
    })
}

pub(crate) fn factors_of(reply: &JsonValue) -> Vec<MultiFactorInfo> {
    list_of(reply, "mfaInfo").filter_map(factor_of).collect()
}

pub(crate) fn stored_factors(record: &JsonValue) -> Vec<MultiFactorInfo> {
    list_of(record, "enrolledFactors")
        .filter_map(|factor| {
            let phone_number = text_of(factor, "phoneNumber");
            let factor_id = match phone_number {
                _ if text_of(factor, "factorId").as_deref() == Some("totp") => FactorId::Totp,
                Some(_) => FactorId::Phone,
                None => return None,
            };
            Some(MultiFactorInfo {
                uid: text_of(factor, "uid")?,
                display_name: text_of(factor, "displayName"),
                enrollment_time: text_of(factor, "enrollmentTime").unwrap_or_default(),
                factor_id,
                phone_number,
            })
        })
        .collect()
}

#[derive(Clone)]
pub(crate) struct PendingSignIn {
    pub hints: Vec<MultiFactorInfo>,
    pub pending_credential: String,
    pub reply: JsonValue,
    pub credential: Option<AuthCredential>,
    pub user: Option<AuthUser>,
}

#[derive(Clone)]
enum Purpose {
    Enroll(Box<AuthUser>),
    SignIn(String),
}

#[derive(Clone)]
pub struct MultiFactorSession {
    pub(crate) auth: Auth,
    purpose: Purpose,
}

impl fmt::Debug for MultiFactorSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.purpose {
            Purpose::Enroll(_) => "MultiFactorSession(enroll)",
            Purpose::SignIn(_) => "MultiFactorSession(signin)",
        })
    }
}

impl MultiFactorSession {
    pub(crate) fn enrolling(&self) -> Result<&AuthUser, FirebaseError> {
        match &self.purpose {
            Purpose::Enroll(user) => Ok(user),
            Purpose::SignIn(_) => Err(FirebaseError::new(
                INVALID_MULTI_FACTOR_SESSION,
                "this session signs in; it cannot enroll",
            )),
        }
    }

    pub(crate) fn signing_in(&self) -> Result<&str, FirebaseError> {
        match &self.purpose {
            Purpose::SignIn(pending) => Ok(pending),
            Purpose::Enroll(_) => Err(FirebaseError::new(
                INVALID_MULTI_FACTOR_SESSION,
                "this session enrolls; it cannot sign in",
            )),
        }
    }
}

pub struct MultiFactorResolver {
    pub hints: Vec<MultiFactorInfo>,
    pub session: MultiFactorSession,
    pending: PendingSignIn,
}

impl fmt::Debug for MultiFactorResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MultiFactorResolver")
            .field("hints", &self.hints.len())
            .finish_non_exhaustive()
    }
}

impl MultiFactorResolver {
    pub(crate) fn new(auth: Auth, pending: PendingSignIn) -> Self {
        Self {
            hints: pending.hints.clone(),
            session: MultiFactorSession {
                auth,
                purpose: Purpose::SignIn(pending.pending_credential.clone()),
            },
            pending,
        }
    }

    pub async fn resolve_sign_in(
        &self,
        assertion: &MultiFactorAssertion,
    ) -> Result<UserCredential, FirebaseError> {
        let mut reply = assertion.sign_in(&self.session).await?;
        if reply.is_object() {
            reply["mfaPendingCredential"] = JsonValue::Null;
        }
        self.session.auth.finish_factor(&self.pending, reply).await
    }
}

pub struct MultiFactorUser {
    auth: Auth,
    user: AuthUser,
}

impl MultiFactorUser {
    pub fn enrolled_factors(&self) -> &[MultiFactorInfo] {
        &self.user.enrolled_factors
    }

    pub fn get_session(&self) -> MultiFactorSession {
        MultiFactorSession {
            auth: self.auth.clone(),
            purpose: Purpose::Enroll(Box::new(self.user.clone())),
        }
    }

    pub async fn enroll(
        &self,
        assertion: &MultiFactorAssertion,
        display_name: Option<&str>,
    ) -> Result<AuthUser, FirebaseError> {
        let reply = assertion.enroll(&self.get_session(), display_name).await?;
        self.auth.take_tokens(&self.user, &reply).await
    }

    pub async fn unenroll(&self, factor_uid: &str) -> Result<AuthUser, FirebaseError> {
        let reply = self
            .auth
            .post_as(
                &self.user,
                "v2",
                "accounts/mfaEnrollment:withdraw",
                json!({ "mfaEnrollmentId": factor_uid }),
            )
            .await?;
        self.auth.take_tokens(&self.user, &reply).await
    }
}

impl Auth {
    pub fn multi_factor(&self, user: &AuthUser) -> MultiFactorUser {
        MultiFactorUser {
            auth: self.clone(),
            user: user.clone(),
        }
    }
}

#[derive(Clone)]
pub enum MultiFactorAssertion {
    Phone(PhoneAuthCredential),
    TotpEnrollment {
        session_info: String,
        verification_code: String,
    },
    TotpSignIn {
        enrollment_id: String,
        verification_code: String,
    },
}

impl fmt::Debug for MultiFactorAssertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MultiFactorAssertion({})", self.factor_id().as_str())
    }
}

impl MultiFactorAssertion {
    pub fn factor_id(&self) -> FactorId {
        match self {
            Self::Phone(_) => FactorId::Phone,
            Self::TotpEnrollment { .. } | Self::TotpSignIn { .. } => FactorId::Totp,
        }
    }

    async fn enroll(
        &self,
        session: &MultiFactorSession,
        display_name: Option<&str>,
    ) -> Result<JsonValue, FirebaseError> {
        let mut body = match self {
            Self::Phone(credential) => json!({ "phoneVerificationInfo": credential.proof()? }),
            Self::TotpEnrollment {
                session_info,
                verification_code,
            } => json!({
                "totpVerificationInfo": {
                    "sessionInfo": session_info,
                    "verificationCode": verification_code,
                },
            }),
            Self::TotpSignIn { .. } => {
                return Err(FirebaseError::new(
                    MISSING_MULTI_FACTOR_INFO,
                    "this assertion signs in; it cannot enroll",
                ));
            }
        };
        if let Some(display_name) = display_name {
            body["displayName"] = json!(display_name);
        }
        session
            .auth
            .post_as(
                session.enrolling()?,
                "v2",
                "accounts/mfaEnrollment:finalize",
                body,
            )
            .await
    }

    async fn sign_in(&self, session: &MultiFactorSession) -> Result<JsonValue, FirebaseError> {
        let pending = session.signing_in()?;
        let body = match self {
            Self::Phone(credential) => json!({
                "mfaPendingCredential": pending,
                "phoneVerificationInfo": credential.proof()?,
            }),
            Self::TotpSignIn {
                enrollment_id,
                verification_code,
            } => json!({
                "mfaPendingCredential": pending,
                "mfaEnrollmentId": enrollment_id,
                "totpVerificationInfo": { "verificationCode": verification_code },
            }),
            Self::TotpEnrollment { .. } => {
                return Err(FirebaseError::new(
                    MISSING_MULTI_FACTOR_INFO,
                    "this assertion enrolls; it cannot sign in",
                ));
            }
        };
        session
            .auth
            .post("v2", "accounts/mfaSignIn:finalize", body)
            .await
    }
}

pub struct PhoneMultiFactorGenerator;

impl PhoneMultiFactorGenerator {
    pub const FACTOR_ID: FactorId = FactorId::Phone;

    pub fn assertion(credential: &PhoneAuthCredential) -> MultiFactorAssertion {
        MultiFactorAssertion::Phone(credential.clone())
    }
}

pub struct TotpMultiFactorGenerator;

impl TotpMultiFactorGenerator {
    pub const FACTOR_ID: FactorId = FactorId::Totp;

    pub async fn generate_secret(
        session: &MultiFactorSession,
    ) -> Result<TotpSecret, FirebaseError> {
        let user = session.enrolling()?;
        let reply = session
            .auth
            .post_as(
                user,
                "v2",
                "accounts/mfaEnrollment:start",
                json!({ "totpEnrollmentInfo": {} }),
            )
            .await?;
        let info = reply.get("totpSessionInfo").cloned().unwrap_or_default();
        let (Some(secret_key), Some(session_info)) = (
            text_of(&info, "sharedSecretKey"),
            text_of(&info, "sessionInfo"),
        ) else {
            return Err(FirebaseError::new(
                INVALID_RESPONSE,
                "the reply has no usable totpSessionInfo",
            ));
        };
        let number = |name: &str| info.get(name).and_then(JsonValue::as_u64);
        Ok(TotpSecret {
            secret_key,
            hashing_algorithm: text_of(&info, "hashingAlgorithm")
                .unwrap_or_else(|| "SHA1".to_owned()),
            code_length: number("verificationCodeLength").unwrap_or(6),
            code_interval_seconds: number("periodSec").unwrap_or(30),
            enrollment_completion_deadline: text_of(&info, "finalizeEnrollmentTime")
                .unwrap_or_default(),
            session_info,
            account: user.email.clone(),
            app_name: session.auth.name().to_owned(),
        })
    }

    pub fn assertion_for_enrollment(
        secret: &TotpSecret,
        verification_code: &str,
    ) -> MultiFactorAssertion {
        MultiFactorAssertion::TotpEnrollment {
            session_info: secret.session_info.clone(),
            verification_code: verification_code.to_owned(),
        }
    }

    pub fn assertion_for_sign_in(
        enrollment_id: &str,
        verification_code: &str,
    ) -> MultiFactorAssertion {
        MultiFactorAssertion::TotpSignIn {
            enrollment_id: enrollment_id.to_owned(),
            verification_code: verification_code.to_owned(),
        }
    }
}

#[derive(Clone)]
pub struct TotpSecret {
    pub secret_key: String,
    pub hashing_algorithm: String,
    pub code_length: u64,
    pub code_interval_seconds: u64,
    pub enrollment_completion_deadline: String,
    session_info: String,
    account: Option<String>,
    app_name: String,
}

impl fmt::Debug for TotpSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TotpSecret").finish_non_exhaustive()
    }
}

impl TotpSecret {
    pub fn generate_qr_code_url(&self, account_name: Option<&str>, issuer: Option<&str>) -> String {
        let account = account_name
            .filter(|name| !name.is_empty())
            .or(self.account.as_deref())
            .unwrap_or("unknownuser");
        let issuer = issuer
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.app_name);
        let (account, issuer) = (form_encode(account), form_encode(issuer));
        format!(
            "otpauth://totp/{issuer}:{account}?secret={}&issuer={issuer}&algorithm={}&digits={}&period={}",
            form_encode(&self.secret_key),
            form_encode(&self.hashing_algorithm),
            self.code_length,
            self.code_interval_seconds,
        )
    }

    pub async fn open_in_otp_app(&self, qr_code_url: &str) -> bool {
        open_url(qr_code_url).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_makes_an_otpauth_link_and_hides_itself() {
        let secret = TotpSecret {
            secret_key: "SECRET".to_owned(),
            hashing_algorithm: "SHA1".to_owned(),
            code_length: 6,
            code_interval_seconds: 30,
            enrollment_completion_deadline: String::new(),
            session_info: "session".to_owned(),
            account: None,
            app_name: "[DEFAULT]".to_owned(),
        };
        assert_eq!(
            secret.generate_qr_code_url(Some("a b@x.test"), Some("My App")),
            "otpauth://totp/My%20App:a%20b%40x.test?secret=SECRET&issuer=My%20App&algorithm=SHA1&digits=6&period=30"
        );
        assert!(
            secret
                .generate_qr_code_url(None, None)
                .contains("unknownuser")
        );
        assert!(!format!("{secret:?}").contains("SECRET"));
    }

    #[test]
    fn a_factor_is_known_by_its_phone_or_its_app() {
        let reply = json!({ "mfaInfo": [
            { "mfaEnrollmentId": "a", "phoneInfo": "+1***0100" },
            { "mfaEnrollmentId": "b", "totpInfo": {} },
            { "mfaEnrollmentId": "c" },
        ] });
        let factors = factors_of(&reply);
        let kinds: Vec<&str> = factors
            .iter()
            .map(|factor| factor.factor_id.as_str())
            .collect();
        assert_eq!(kinds, ["phone", "totp"]);
    }
}
