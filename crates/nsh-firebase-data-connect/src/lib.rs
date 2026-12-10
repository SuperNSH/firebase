use nsh_firebase_core::error::FirebaseError;

#[derive(Debug, Clone, Copy, Default)]
pub struct DataConnect;

impl DataConnect {
    pub async fn execute_query(&self, _operation: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn execute_mutation(&self, _operation: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }
}

fn unavailable() -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        "Firebase Data Connect is not implemented in nsh-firebase yet",
    )
}
