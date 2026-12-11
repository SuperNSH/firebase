use std::time::Duration;

use serde_json::Value as JsonValue;

use nsh_firebase_core::{EmulatorEndpoint, FirebaseError};

use crate::serializer::{decode, encode};

pub const DEFAULT_REGION: &str = "us-central1";

pub const EMULATOR_PORT: u16 = 15_001;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(90);

pub const OK: &str = "functions/ok";
pub const CANCELLED: &str = "functions/cancelled";
pub const UNKNOWN: &str = "functions/unknown";
pub const INVALID_ARGUMENT: &str = "functions/invalid-argument";
pub const DEADLINE_EXCEEDED: &str = "functions/deadline-exceeded";
pub const NOT_FOUND: &str = "functions/not-found";
pub const ALREADY_EXISTS: &str = "functions/already-exists";
pub const PERMISSION_DENIED: &str = "functions/permission-denied";
pub const UNAUTHENTICATED: &str = "functions/unauthenticated";
pub const RESOURCE_EXHAUSTED: &str = "functions/resource-exhausted";
pub const FAILED_PRECONDITION: &str = "functions/failed-precondition";
pub const ABORTED: &str = "functions/aborted";
pub const OUT_OF_RANGE: &str = "functions/out-of-range";
pub const UNIMPLEMENTED: &str = "functions/unimplemented";
pub const INTERNAL: &str = "functions/internal";
pub const UNAVAILABLE: &str = "functions/unavailable";
pub const DATA_LOSS: &str = "functions/data-loss";
pub const UNSUPPORTED_TYPE: &str = "functions/unsupported-type";
pub const FAILED_TO_PARSE_WRAPPED_NUMBER: &str = "functions/failed-to-parse-wrapped-number";

#[derive(Clone)]
pub struct FunctionsConfig {
    pub region: String,
    pub custom_domain: Option<String>,
    pub emulator: Option<EmulatorEndpoint>,
}

impl Default for FunctionsConfig {
    fn default() -> Self {
        Self {
            region: DEFAULT_REGION.to_owned(),
            custom_domain: None,
            emulator: None,
        }
    }
}

impl FunctionsConfig {
    pub fn region_or_custom_domain(value: &str) -> Self {
        if value.is_empty() {
            Self::default()
        } else if has_scheme(value, "http://") || has_scheme(value, "https://") {
            Self {
                custom_domain: Some(value.trim_end_matches('/').to_owned()),
                ..Self::default()
            }
        } else {
            Self {
                region: value.to_owned(),
                ..Self::default()
            }
        }
    }
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

pub fn callable_url(config: &FunctionsConfig, project_id: &str, name: &str) -> String {
    let region = &config.region;
    match (&config.emulator, &config.custom_domain) {
        (Some(endpoint), _) => format!("{}/{project_id}/{region}/{name}", endpoint.base_url()),
        (None, Some(domain)) => format!("{domain}/{name}"),
        (None, None) => format!("https://{region}-{project_id}.cloudfunctions.net/{name}"),
    }
}

pub fn keeps_tokens_private(url: &str) -> bool {
    if has_scheme(url, "http") {
        return true;
    }
    if !has_scheme(url, "http://") {
        return false;
    }
    let rest = &url["http://".len()..];
    ["localhost", "127.0.0.1", "10.0.2.2", "[::1]"]
        .iter()
        .any(|host| {
            has_scheme(rest, host)
                && matches!(rest.as_bytes().get(host.len()), None | Some(b':' | b'/'))
        })
}

pub fn request_body(data: &JsonValue) -> String {
    serde_json::json!({ "data": encode(data) }).to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionsError {
    pub code: String,
    pub message: String,
    pub native_code: Option<String>,
    pub details: Option<Box<JsonValue>>,
}

impl FunctionsError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            native_code: None,
            details: None,
        }
    }

    pub fn to_firebase(&self) -> FirebaseError {
        FirebaseError {
            code: self.code.clone(),
            message: self.message.clone(),
            native_code: self.native_code.clone(),
        }
    }
}

impl From<FirebaseError> for FunctionsError {
    fn from(error: FirebaseError) -> Self {
        if error.code == nsh_firebase_core::error::TIMEOUT {
            return Self::new(DEADLINE_EXCEEDED, "the function did not answer in time");
        }
        Self {
            code: error.code,
            message: error.message,
            native_code: error.native_code,
            details: None,
        }
    }
}

impl From<FunctionsError> for FirebaseError {
    fn from(error: FunctionsError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            native_code: error.native_code,
        }
    }
}

impl std::fmt::Display for FunctionsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.native_code {
            Some(native) => write!(f, "{} ({}): {}", self.code, native, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for FunctionsError {}

fn canonical_client_code(canonical: &str) -> Option<&'static str> {
    Some(match canonical {
        "OK" => "ok",
        "CANCELLED" => "cancelled",
        "UNKNOWN" => "unknown",
        "INVALID_ARGUMENT" => "invalid-argument",
        "DEADLINE_EXCEEDED" => "deadline-exceeded",
        "NOT_FOUND" => "not-found",
        "ALREADY_EXISTS" => "already-exists",
        "PERMISSION_DENIED" => "permission-denied",
        "UNAUTHENTICATED" => "unauthenticated",
        "RESOURCE_EXHAUSTED" => "resource-exhausted",
        "FAILED_PRECONDITION" => "failed-precondition",
        "ABORTED" => "aborted",
        "OUT_OF_RANGE" => "out-of-range",
        "UNIMPLEMENTED" => "unimplemented",
        "INTERNAL" => "internal",
        "UNAVAILABLE" => "unavailable",
        "DATA_LOSS" => "data-loss",
        _ => return None,
    })
}

fn client_code_for_status(status: u16) -> &'static str {
    match status {
        200..=299 => "ok",
        0 | 500 => "internal",
        400 => "invalid-argument",
        401 => "unauthenticated",
        403 => "permission-denied",
        404 => "not-found",
        409 => "aborted",
        429 => "resource-exhausted",
        499 => "cancelled",
        501 => "unimplemented",
        503 => "unavailable",
        504 => "deadline-exceeded",
        _ => "unknown",
    }
}

pub fn error_for_response(status: u16, body: Option<&JsonValue>) -> Option<FunctionsError> {
    let suffix = match status {
        0 => String::new(),
        status => format!(" [{status}]"),
    };
    let mut code = client_code_for_status(status);
    let mut description = code.to_owned();
    let mut details = None;
    if let Some(error) = body.and_then(|body| body.get("error")) {
        if let Some(canonical) = error.get("status").and_then(|status| status.as_str()) {
            let Some(client_code) = canonical_client_code(canonical) else {
                return Some(FunctionsError::new(
                    INTERNAL,
                    format!("Unknown backend error status: {canonical}{suffix}"),
                ));
            };
            code = client_code;
            description = format!("Backend error status: {canonical}");
        }
        if let Some(message) = error.get("message").and_then(|message| message.as_str()) {
            description = message.to_owned();
        }
        if let Some(found) = error.get("details") {
            match decode(found) {
                Ok(found) => details = Some(Box::new(serde_json::json!([found]))),
                Err(error) => return Some(error),
            }
        }
    }
    if code == "ok" {
        return None;
    }
    let prefixed = format!("functions/{code}");
    Some(FunctionsError {
        code: prefixed,
        message: format!("{description}{suffix}"),
        native_code: None,
        details,
    })
}

pub fn result_from_response(status: u16, text: &str) -> Result<JsonValue, FunctionsError> {
    let parsed: Option<JsonValue> = serde_json::from_str(text).ok();
    if let Some(error) = error_for_response(status, parsed.as_ref()) {
        return Err(error);
    }
    let Some(body) = parsed.filter(|body| match body {
        JsonValue::Null => false,
        JsonValue::Bool(false) => false,
        JsonValue::Number(number) => number.as_f64() == Some(0.0),
        JsonValue::String(text) => text.is_empty(),
        _ => true,
    }) else {
        return Err(FunctionsError::new(
            INTERNAL,
            "Response is not valid JSON object.",
        ));
    };
    match body.get("data") {
        Some(data) => decode(data),
        None => match body.get("result") {
            Some(result) => decode(result),
            None => Err(FunctionsError::new(
                INTERNAL,
                "Response is missing data field.",
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(emulator: bool) -> FunctionsConfig {
        FunctionsConfig {
            emulator: emulator.then(|| EmulatorEndpoint::new(EMULATOR_PORT)),
            ..FunctionsConfig::default()
        }
    }

    #[test]
    fn the_emulator_url_is_origin_project_region_name() {
        assert_eq!(
            callable_url(&config(true), "demo-nsh", "ping"),
            "http://127.0.0.1:15001/demo-nsh/us-central1/ping"
        );
    }

    #[test]
    fn a_host_override_keeps_the_project_region_name_path() {
        let with_host = FunctionsConfig {
            emulator: Some(EmulatorEndpoint {
                host: Some("10.0.0.2".to_owned()),
                port: 5001,
            }),
            ..config(true)
        };
        assert_eq!(
            callable_url(&with_host, "demo-nsh", "add"),
            "http://10.0.0.2:5001/demo-nsh/us-central1/add"
        );
    }

    #[test]
    fn production_builds_the_region_prefixed_host() {
        assert_eq!(
            callable_url(&config(false), "my-proj", "add"),
            "https://us-central1-my-proj.cloudfunctions.net/add"
        );
    }

    #[test]
    fn the_body_always_carries_data_null_when_absent() {
        assert_eq!(request_body(&JsonValue::Null), r#"{"data":null}"#);
        assert_eq!(
            request_body(&json!({"a": 1, "b": 2})),
            r#"{"data":{"a":1,"b":2}}"#
        );
    }

    #[test]
    fn a_result_answer_maps_and_the_legacy_data_key_wins_first() {
        let result = result_from_response(200, r#"{"result":{"sum":3}}"#).unwrap();
        assert_eq!(result, json!({"sum": 3}));
        let data = result_from_response(200, r#"{"data":{"sum":7}}"#).unwrap();
        assert_eq!(data, json!({"sum": 7}));
        let first = result_from_response(200, r#"{"data":1,"result":2}"#).unwrap();
        assert_eq!(first, json!(1));
    }

    #[test]
    fn a_2xx_answer_without_data_or_result_is_internal() {
        let error = result_from_response(200, r#"{"other":1}"#).unwrap_err();
        assert_eq!(error.code, INTERNAL);
        assert_eq!(error.message, "Response is missing data field.");
    }

    #[test]
    fn a_2xx_body_that_is_not_json_is_internal() {
        let error = result_from_response(200, "<html>hi</html>").unwrap_err();
        assert_eq!(error.code, INTERNAL);
        assert_eq!(error.message, "Response is not valid JSON object.");
    }

    #[test]
    fn a_backend_error_maps_to_its_functions_code() {
        let body =
            json!({"error": {"status": "INVALID_ARGUMENT", "message": "a and b must be numbers"}});
        let error = error_for_response(400, Some(&body)).unwrap();
        assert_eq!(error.code, INVALID_ARGUMENT);
        assert_eq!(error.message, "a and b must be numbers [400]");
        assert_eq!(error.details, None);
    }

    #[test]
    fn details_reach_the_error_whenever_the_key_exists() {
        let body = json!({"error": {"status": "FAILED_PRECONDITION", "message": "no", "details": {"retry": true}}});
        let error = error_for_response(400, Some(&body)).unwrap();
        assert_eq!(error.code, FAILED_PRECONDITION);
        assert_eq!(error.details, Some(Box::new(json!({"retry": true}))));

        let null_details =
            json!({"error": {"status": "INTERNAL", "message": "x", "details": null}});
        assert_eq!(
            error_for_response(500, Some(&null_details))
                .unwrap()
                .details,
            Some(Box::new(JsonValue::Null))
        );
    }

    #[test]
    fn an_unknown_canonical_status_is_internal_not_the_status_default() {
        let body = json!({"error": {"status": "WEIRD", "message": "m"}});
        let error = error_for_response(400, Some(&body)).unwrap();
        assert_eq!(error.code, INTERNAL);
        assert_eq!(error.message, "Unknown backend error status: WEIRD [400]");
    }

    #[test]
    fn a_status_without_a_body_still_names_the_code() {
        let error = error_for_response(404, None).unwrap();
        assert_eq!(error.code, NOT_FOUND);
        assert_eq!(error.message, "not-found [404]");
        let internal = error_for_response(500, None).unwrap();
        assert_eq!(internal.code, INTERNAL);
    }

    #[test]
    fn a_success_status_is_no_error_even_with_a_body() {
        assert_eq!(error_for_response(200, None), None);
        let body = json!({"error": {"status": "OK", "message": "fine"}});
        assert_eq!(error_for_response(200, Some(&body)), None);
    }

    #[test]
    fn status_fallbacks_match_the_sdk_table() {
        for (status, code) in [
            (0u16, "internal"),
            (400, "invalid-argument"),
            (401, "unauthenticated"),
            (403, "permission-denied"),
            (404, "not-found"),
            (409, "aborted"),
            (429, "resource-exhausted"),
            (499, "cancelled"),
            (500, "internal"),
            (501, "unimplemented"),
            (503, "unavailable"),
            (504, "deadline-exceeded"),
            (418, "unknown"),
        ] {
            let error = error_for_response(status, None).unwrap();
            assert_eq!(error.code, format!("functions/{code}"), "status {status}");
        }
    }

    #[test]
    fn firebase_errors_round_trip_through_functions_errors() {
        let refused = FunctionsError::from(FirebaseError::from_host_code(
            "ERR_ACCESS_DENIED",
            "not granted",
        ));
        assert_eq!(refused.code, "core/access-denied");
        assert_eq!(refused.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
        let back: FirebaseError = refused.clone().into();
        assert_eq!(back.code, "core/access-denied");
        assert_eq!(
            refused.to_string(),
            "core/access-denied (ERR_ACCESS_DENIED): not granted"
        );
    }
}
