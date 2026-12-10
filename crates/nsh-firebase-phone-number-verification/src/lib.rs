use nsh_firebase_core::error::FirebaseError;

#[derive(Debug, Clone, Copy, Default)]
pub struct PhoneNumberVerification;

impl PhoneNumberVerification {
    pub fn is_supported(&self) -> bool {
        false
    }

    pub async fn support_info(&self, _sim_slot: Option<u32>) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn verified_number(&self) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn enable_test_session(&self, _token: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn digital_credential_payload(&self, _nonce: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn exchange_credential(&self, _response: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }
}

fn unavailable() -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        "Firebase Phone Number Verification is not implemented in nsh-firebase yet",
    )
}
