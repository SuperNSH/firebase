use nsh_firebase_core::{
    FirebaseError,
    error::INVALID_ARGUMENT,
    tiered::default_host,
    wire::{WireCall, call},
    wire_gen::{
        Empty, PhoneNumberVerificationDigitalCredentialPayload,
        PhoneNumberVerificationDigitalCredentialPayloadArgs,
        PhoneNumberVerificationEnableTestSession, PhoneNumberVerificationEnableTestSessionArgs,
        PhoneNumberVerificationExchangeCredential, PhoneNumberVerificationExchangeCredentialArgs,
        PhoneNumberVerificationSupportInfo, PhoneNumberVerificationSupportInfoArgs,
        PhoneNumberVerificationVerifiedNumber,
    },
};
use serde_json::Value as JsonValue;

pub use nsh_firebase_core::wire_gen::{
    VerificationSupport as VerificationSupportResult,
    codes::phone_number_verification as pnv_error_code,
};

#[derive(Clone, PartialEq)]
pub struct VerifiedPhoneNumberTokenResult {
    pub phone_number: String,
    pub token: String,
    pub expiration_timestamp_ms: i64,
    pub issued_at_timestamp_ms: i64,
    pub nonce: Option<String>,
    pub claims: Option<JsonValue>,
}

impl std::fmt::Debug for VerifiedPhoneNumberTokenResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VerifiedPhoneNumberTokenResult")
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PhoneNumberVerification;

pub fn get_phone_number_verification() -> PhoneNumberVerification {
    PhoneNumberVerification
}

async fn send<C: WireCall>(args: &C::Args) -> Result<C::Reply, FirebaseError> {
    call::<C>(&*default_host(), args).await
}

fn check_text(method: &str, value: &str) -> Result<(), FirebaseError> {
    if value.len() > 900 {
        return Err(FirebaseError::new(
            INVALID_ARGUMENT,
            format!("phone_number_verification.{method} needs a non-empty string"),
        ));
    }
    Ok(())
}

impl PhoneNumberVerification {
    pub fn is_supported(&self) -> bool {
        default_host()
            .capabilities()
            .is_none_or(|capabilities| capabilities.lists(PhoneNumberVerificationSupportInfo::NAME))
    }

    pub async fn support_info(
        &self,
        sim_slot: Option<u32>,
    ) -> Result<Vec<VerificationSupportResult>, FirebaseError> {
        let args = PhoneNumberVerificationSupportInfoArgs {
            sim_slot: Some(sim_slot.map_or(0, i64::from)),
        };
        Ok(send::<PhoneNumberVerificationSupportInfo>(&args)
            .await?
            .results)
    }

    pub async fn verified_number(&self) -> Result<VerifiedPhoneNumberTokenResult, FirebaseError> {
        let reply = send::<PhoneNumberVerificationVerifiedNumber>(&Empty::default()).await?;
        Ok(VerifiedPhoneNumberTokenResult {
            phone_number: reply.phone_number,
            token: reply.token,
            expiration_timestamp_ms: reply.expiration_timestamp,
            issued_at_timestamp_ms: reply.issued_at_timestamp,
            nonce: reply.nonce.filter(String::is_empty),
            claims: reply.claims,
        })
    }

    pub async fn enable_test_session(&self, token: &str) -> Result<(), FirebaseError> {
        check_text("enable_test_session", token)?;
        let args = PhoneNumberVerificationEnableTestSessionArgs {
            token: token.to_owned(),
        };
        send::<PhoneNumberVerificationEnableTestSession>(&args).await?;
        Ok(())
    }

    pub async fn digital_credential_payload(&self, nonce: &str) -> Result<String, FirebaseError> {
        check_text("digital_credential_payload", nonce)?;
        let args = PhoneNumberVerificationDigitalCredentialPayloadArgs {
            nonce: nonce.to_owned(),
        };
        Ok(
            send::<PhoneNumberVerificationDigitalCredentialPayload>(&args)
                .await?
                .payload,
        )
    }

    pub async fn exchange_credential(
        &self,
        response: &str,
    ) -> Result<VerifiedPhoneNumberTokenResult, FirebaseError> {
        check_text("exchange_credential", response)?;
        let args = PhoneNumberVerificationExchangeCredentialArgs {
            response: response.to_owned(),
        };
        let reply = send::<PhoneNumberVerificationExchangeCredential>(&args).await?;
        Ok(VerifiedPhoneNumberTokenResult {
            phone_number: reply.phone_number,
            token: reply.token,
            expiration_timestamp_ms: reply.expiration_timestamp,
            issued_at_timestamp_ms: reply.issued_at_timestamp,
            nonce: reply.nonce.filter(String::is_empty),
            claims: reply.claims,
        })
    }
}
