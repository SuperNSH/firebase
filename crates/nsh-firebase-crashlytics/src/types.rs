use nsh_firebase_core::error::FirebaseError;
use serde_json::Value as JsonValue;

pub const UNAVAILABLE: &str = "crashlytics/unavailable";

pub const NEEDS_NATIVE_TIER: &str = "Firebase Crashlytics needs the native tier: iOS/Android host with firebase.crashlytics.* handlers (Crashlytics has no REST — no honest pure tier exists)";

pub mod wire {
    pub const LOG: &str = "firebase.crashlytics.log";
    pub const SET_USER_ID: &str = "firebase.crashlytics.setUserId";
    pub const SET_CUSTOM_KEY: &str = "firebase.crashlytics.setCustomKey";
    pub const RECORD_ERROR: &str = "firebase.crashlytics.recordError";
    pub const SEND_UNSENT_REPORTS: &str = "firebase.crashlytics.sendUnsentReports";
    pub const DID_CRASH: &str = "firebase.crashlytics.didCrashDuringPreviousExecution";
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordError {
    pub code: i64,
    pub message: String,
    pub stack: Option<String>,
}

impl RecordError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            stack: None,
        }
    }

    pub fn stack(mut self, stack: impl Into<String>) -> Self {
        self.stack = Some(stack.into());
        self
    }
}

pub(crate) fn is_custom_value(value: &JsonValue) -> bool {
    value.is_string() || value.is_number() || value.is_boolean()
}

pub(crate) fn unavailable_error() -> FirebaseError {
    FirebaseError {
        code: UNAVAILABLE.to_owned(),
        message: NEEDS_NATIVE_TIER.to_owned(),
        native_code: Some("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM".to_owned()),
    }
}
