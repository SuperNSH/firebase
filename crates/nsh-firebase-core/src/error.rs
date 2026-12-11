use crate::redact::redact;

pub const ACCESS_DENIED: &str = "core/access-denied";
pub const HOST_ERROR: &str = "core/host-error";
pub const UNAVAILABLE: &str = "core/unavailable";
pub const TIMEOUT: &str = "core/timeout";
pub const NETWORK: &str = "core/network";
pub const INVALID_ARGUMENT: &str = "core/invalid-argument";
pub const NO_APP: &str = "core/no-app";
pub const DUPLICATE_APP: &str = "core/duplicate-app";
pub const APP_DELETED: &str = "core/app-deleted";
pub const NOT_CONFIGURED: &str = "core/not-configured";
pub const CONFIG_MISMATCH: &str = "core/config-mismatch";
pub const CANCELLED: &str = "core/cancelled";
pub const QUOTA_EXCEEDED: &str = "core/quota-exceeded";

const CODED_PREFIX: &str = "nshfb2:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseError {
    pub code: String,
    pub message: String,
    pub native_code: Option<String>,
}

impl FirebaseError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: redact(&message.into()),
            native_code: None,
        }
    }

    pub fn from_host_code(native_code: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        if let Some(coded) = Self::from_coded_message(&message) {
            return coded;
        }
        let stable = match native_code {
            "ERR_ACCESS_DENIED" => ACCESS_DENIED,
            "ERR_NSH_HOST_ERROR" => HOST_ERROR,
            "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM" => UNAVAILABLE,
            "ERR_NSH_QUOTA_EXCEEDED" => QUOTA_EXCEEDED,
            "ETIMEDOUT" => TIMEOUT,
            _ => NETWORK,
        };
        Self {
            code: stable.to_owned(),
            message: redact(&message),
            native_code: Some(native_code.to_owned()),
        }
    }

    pub fn from_coded_message(message: &str) -> Option<Self> {
        let (_, json) = message.split_once(CODED_PREFIX)?;
        let failure: serde_json::Value =
            serde_json::from_str(json).unwrap_or_else(|_| serde_json::json!({ "code": NETWORK }));
        let text = failure["message"].as_str();
        Some(Self {
            code: failure["code"].as_str()?.to_owned(),
            message: redact(text.unwrap_or("the native call failed")),
            native_code: failure["details"]["nativeCode"].as_str().map(str::to_owned),
        })
    }

    pub fn from_transport_message(message: &str) -> Self {
        let refused = message.contains("is not granted") || message.contains("ERR_ACCESS_DENIED");
        let code = if refused { ACCESS_DENIED } else { NETWORK };
        Self {
            code: code.to_owned(),
            message: redact(message),
            native_code: refused.then(|| "ERR_ACCESS_DENIED".to_owned()),
        }
    }
}

impl std::fmt::Display for FirebaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.native_code {
            Some(native) => write!(f, "{} ({}): {}", self.code, native, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for FirebaseError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_codes_map_to_their_stable_codes() {
        let denied = FirebaseError::from_host_code("ERR_ACCESS_DENIED", "refused");
        assert_eq!(denied.code, ACCESS_DENIED);
        assert_eq!(denied.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
        assert_eq!(
            FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", "boom").code,
            HOST_ERROR
        );
        assert_eq!(
            FirebaseError::from_host_code("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM", "none").code,
            UNAVAILABLE
        );
        assert_eq!(
            FirebaseError::from_host_code("ETIMEDOUT", "slow").code,
            TIMEOUT
        );
    }

    #[test]
    fn an_unknown_host_code_is_a_network_failure() {
        let error = FirebaseError::from_host_code("ERR_WEIRD", "?");
        assert_eq!(error.code, NETWORK);
        assert_eq!(error.native_code.as_deref(), Some("ERR_WEIRD"));
    }

    #[test]
    fn a_refusal_message_maps_to_access_denied() {
        let error = FirebaseError::from_transport_message(
            "fetch GET https://evil.io/ is not granted: add `evil.io` to capabilities.network",
        );
        assert_eq!(error.code, ACCESS_DENIED);
        assert_eq!(error.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
    }

    #[test]
    fn a_coded_host_failure_keeps_its_code() {
        let error = FirebaseError::from_host_code(
            "ERR_NSH_HOST_ERROR",
            r#"nshfb2:{"code":"messaging/token-failed","message":"no token","details":{"nativeCode":"FIS_AUTH_ERROR"}}"#,
        );
        assert_eq!(error.code, "messaging/token-failed");
        assert_eq!(error.message, "no token");
        assert_eq!(error.native_code.as_deref(), Some("FIS_AUTH_ERROR"));
    }

    #[test]
    fn a_plain_host_failure_stays_a_host_error() {
        let error = FirebaseError::from_host_code("ERR_NSH_HOST_ERROR", "nshfb2: not json");
        assert_eq!(error.code, HOST_ERROR);
    }

    #[test]
    fn a_refusal_never_repeats_the_query_of_its_url() {
        let error = FirebaseError::from_transport_message(
            "fetch POST https://a.test/v1/accounts:signUp?key=demo-nsh-fake-api-key is not granted",
        );
        assert_eq!(error.code, ACCESS_DENIED);
        assert!(!error.to_string().contains("demo-nsh-fake-api-key"));
    }

    #[test]
    fn display_keeps_the_native_code_visible() {
        let error = FirebaseError::from_host_code("ERR_ACCESS_DENIED", "refused");
        assert_eq!(
            error.to_string(),
            "core/access-denied (ERR_ACCESS_DENIED): refused"
        );
    }
}
