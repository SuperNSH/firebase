use nsh_firebase_core::{FirebaseError, wire_gen::codes::ai as codes};
use serde_json::Value as JsonValue;

use crate::{enums::ServerErrorKind, response::GenerateContentResponse};

pub use nsh_firebase_core::wire_gen::codes::ai as ai_error_code;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomErrorData {
    pub status: Option<u16>,
    pub kind: Option<ServerErrorKind>,
    pub error_details: Vec<JsonValue>,
    pub response: Option<GenerateContentResponse>,
}

#[derive(Clone, PartialEq)]
pub struct AIError {
    pub code: String,
    pub message: String,
    pub native_code: Option<String>,
    pub custom_error_data: Option<Box<CustomErrorData>>,
}

impl AIError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self::from(FirebaseError::new(code, message))
    }

    pub fn kind(&self) -> Option<ServerErrorKind> {
        self.custom_error_data.as_ref()?.kind
    }

    pub(crate) fn with_data(mut self, data: CustomErrorData) -> Self {
        self.custom_error_data = Some(Box::new(data));
        self
    }
}

impl From<FirebaseError> for AIError {
    fn from(error: FirebaseError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            native_code: error.native_code,
            custom_error_data: None,
        }
    }
}

impl From<AIError> for FirebaseError {
    fn from(error: AIError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            native_code: error.native_code,
        }
    }
}

impl std::fmt::Display for AIError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.native_code {
            Some(native) => write!(f, "{} ({native}): {}", self.code, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::fmt::Debug for AIError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AIError")
            .field("code", &self.code)
            .field("message", &self.message)
            .field("native_code", &self.native_code)
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

impl std::error::Error for AIError {}

fn kind_of(message: &str, status: &str, details: &[JsonValue]) -> ServerErrorKind {
    let has_reason = |reason: &str| details.iter().any(|detail| detail["reason"] == reason);
    if has_reason("API_KEY_INVALID") {
        return ServerErrorKind::InvalidApiKey;
    }
    if message == "User location is not supported for the API use." {
        return ServerErrorKind::UnsupportedUserLocation;
    }
    if message.to_lowercase().contains("quota") {
        return ServerErrorKind::QuotaExceeded;
    }
    let is_disabled = has_reason("SERVICE_DISABLED")
        || status == "PERMISSION_DENIED"
            && details
                .iter()
                .any(|detail| detail["metadata"]["service"] == "firebasevertexai.googleapis.com");
    if is_disabled {
        ServerErrorKind::ServiceApiNotEnabled
    } else {
        ServerErrorKind::ServerError
    }
}

pub(crate) fn server_error(status: Option<u16>, body: &JsonValue) -> AIError {
    let error = &body["error"];
    let message = error["message"].as_str().unwrap_or_default();
    let details = error["details"].as_array().cloned().unwrap_or_default();
    let kind = kind_of(
        message,
        error["status"].as_str().unwrap_or_default(),
        &details,
    );
    let (code, text) = match (kind, status) {
        (ServerErrorKind::ServiceApiNotEnabled, _) => (
            codes::API_NOT_ENABLED,
            "the Firebase AI API (firebasevertexai.googleapis.com) is not enabled in this Firebase project: choose Get started under AI Logic in the Firebase console, then wait a few minutes".to_owned(),
        ),
        (_, None) => (codes::FETCH_ERROR, "the service failed".to_owned()),
        (_, Some(status)) => (codes::FETCH_ERROR, format!("the service answered {status}")),
    };
    let text = if code == codes::FETCH_ERROR && !message.is_empty() {
        format!("{text}: {message}")
    } else {
        text
    };
    AIError::new(code, text).with_data(CustomErrorData {
        status,
        kind: Some(kind),
        error_details: details,
        response: None,
    })
}
