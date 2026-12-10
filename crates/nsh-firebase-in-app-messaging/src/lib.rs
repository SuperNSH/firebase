use nsh_firebase_core::error::FirebaseError;

#[derive(Debug, Clone, Copy, Default)]
pub struct InAppMessaging;

impl InAppMessaging {
    pub fn is_supported(&self) -> bool {
        false
    }

    pub async fn trigger_event(&self, _event_id: &str) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn set_suppressed(&self, _suppressed: bool) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }

    pub async fn set_data_collection_enabled(&self, _enabled: bool) -> Result<(), FirebaseError> {
        let _ = unavailable();
        Ok(())
    }
}

fn unavailable() -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        "Firebase In-App Messaging is not implemented in nsh-firebase yet",
    )
}
