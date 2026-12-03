use nsh_firebase_core::FirebaseError;
use serde_json::Value as JsonValue;

pub const INVALID_ARGUMENT: &str = "app-check/invalid-argument";
pub const NEEDS_ATTESTATION: &str = "app-check/needs-attestation";
pub const INVALID_DEBUG_TOKEN: &str = "app-check/invalid-debug-token";
pub const EXCHANGE_FAILED: &str = "app-check/exchange-failed";
pub const INVALID_RESPONSE: &str = "app-check/invalid-response";

pub(crate) fn reply_error(status: u16, body: &str) -> FirebaseError {
    let detail = serde_json::from_str::<JsonValue>(body)
        .ok()
        .and_then(|reply| {
            reply
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(JsonValue::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "the server gave no error message".to_owned());
    let (code, why) = if (400..=403).contains(&status) {
        (INVALID_DEBUG_TOKEN, "the exchange refused the debug token")
    } else {
        (EXCHANGE_FAILED, "the exchange failed")
    };
    FirebaseError::new(code, format!("{why} (HTTP {status}: {detail})"))
}

pub(crate) fn invalid_response(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_RESPONSE, message)
}

pub(crate) fn needs_attestation() -> FirebaseError {
    FirebaseError::new(
        NEEDS_ATTESTATION,
        "the pure tier has no device attestor (DeviceCheck/App Attest on iOS, Play Integrity on \
         Android): call getToken with debug:true and a debug token registered in the Firebase \
         console",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_maps_to_invalid_debug_token_with_the_server_text() {
        let error = reply_error(
            403,
            r#"{"error":{"code":403,"message":"App attestation failed.","status":"PERMISSION_DENIED"}}"#,
        );
        assert_eq!(error.code, INVALID_DEBUG_TOKEN);
        assert!(error.message.contains("App attestation failed."));
        assert!(error.message.contains("HTTP 403"));
    }

    #[test]
    fn the_refusal_range_covers_400_to_403_only() {
        for status in [400_u16, 401, 403] {
            assert_eq!(reply_error(status, "{}").code, INVALID_DEBUG_TOKEN);
        }
        assert_eq!(reply_error(500, "{}").code, EXCHANGE_FAILED);
        assert_eq!(reply_error(429, "{}").code, EXCHANGE_FAILED);
    }

    #[test]
    fn a_body_without_an_error_message_still_maps() {
        let error = reply_error(500, "<html>busy</html>");
        assert_eq!(error.code, EXCHANGE_FAILED);
        assert!(error.message.contains("the server gave no error message"));
    }
}
