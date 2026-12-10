use nsh_firebase_core::error::FirebaseError;

#[derive(Debug, Clone, Copy, Default)]
pub struct AppDistribution;

impl AppDistribution {
    pub fn is_supported(&self) -> bool {
        false
    }

    pub async fn is_tester_signed_in(&self) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn sign_in_tester(&self) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn sign_out_tester(&self) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn check_for_update(&self) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }
}

fn unavailable() -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        "Firebase App Distribution is not implemented in nsh-firebase yet",
    )
}
