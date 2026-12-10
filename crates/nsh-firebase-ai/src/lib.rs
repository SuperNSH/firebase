use nsh_firebase_core::error::FirebaseError;

#[derive(Debug, Clone, Copy, Default)]
pub struct FirebaseAi;

impl FirebaseAi {
    pub async fn generate_content(&self, _model: &str, _prompt: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }
}

fn unavailable() -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        "Firebase AI is not implemented in nsh-firebase yet",
    )
}
