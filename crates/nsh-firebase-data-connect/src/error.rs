use nsh_firebase_core::FirebaseError;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value as JsonValue;

pub const UNAUTHORIZED: &str = "data-connect/unauthorized";
pub const CACHE_MISS: &str = "data-connect/cache-miss";
pub const CODEC_FAILED: &str = "data-connect/codec-failed";
pub const PARTIAL_ERROR: &str = "data-connect/partial-error";
pub const INVALID_ARGUMENT: &str = "data-connect/invalid-argument";
pub const OTHER: &str = "data-connect/other";

pub type DataConnectFieldPathSegment = String;
pub type DataConnectListIndexPathSegment = u64;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum PathSegment {
    Field(DataConnectFieldPathSegment),
    Index(DataConnectListIndexPathSegment),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataConnectOperationFailureResponseErrorInfo {
    pub message: String,
    pub path: Vec<PathSegment>,
}

impl DataConnectOperationFailureResponseErrorInfo {
    fn read(error: &JsonValue) -> Self {
        let segments = error["path"].as_array().map(Vec::as_slice);
        Self {
            message: error["message"]
                .as_str()
                .unwrap_or("unknown error")
                .to_owned(),
            path: segments
                .unwrap_or_default()
                .iter()
                .filter_map(|segment| PathSegment::deserialize(segment).ok())
                .collect(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct DataConnectOperationFailureResponse {
    pub errors: Vec<DataConnectOperationFailureResponseErrorInfo>,
    pub raw_data: JsonValue,
}

impl DataConnectOperationFailureResponse {
    pub fn data<Data: DeserializeOwned>(&self) -> Option<Data> {
        Data::deserialize(&self.raw_data).ok()
    }
}

impl std::fmt::Debug for DataConnectOperationFailureResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} errors", self.errors.len())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataConnectError {
    pub code: String,
    pub message: String,
    pub native_code: Option<String>,
    pub response: Option<Box<DataConnectOperationFailureResponse>>,
}

impl DataConnectError {
    pub fn new(code: &str, message: &str) -> Self {
        FirebaseError::new(code, message).into()
    }

    pub(crate) fn partial(errors: &[JsonValue], raw_data: &JsonValue) -> Self {
        let response = DataConnectOperationFailureResponse {
            errors: errors
                .iter()
                .map(DataConnectOperationFailureResponseErrorInfo::read)
                .collect(),
            raw_data: raw_data.clone(),
        };
        Self {
            response: Some(Box::new(response)),
            ..Self::new(PARTIAL_ERROR, "the operation failed, at least in part")
        }
    }
}

impl std::fmt::Display for DataConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.native_code {
            Some(native) => write!(f, "{} ({}): {}", self.code, native, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for DataConnectError {}

impl From<FirebaseError> for DataConnectError {
    fn from(error: FirebaseError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            native_code: error.native_code,
            response: None,
        }
    }
}
