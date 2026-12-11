use nsh_core::element::HttpResponse;
use nsh_firebase_core::error::{FirebaseError, INVALID_ARGUMENT};
use serde_json::{Map, Value as JsonValue};

pub const EMULATOR_PORT: u16 = 18_080;
pub const PRODUCTION_BASE: &str = "https://firestore.googleapis.com";
pub const DEFAULT_DATABASE: &str = "(default)";

pub const INVALID_RESPONSE: &str = "firestore/invalid-response";
pub const INVALID_DATA: &str = "firestore/invalid-data";

pub const CANCELLED: &str = "firestore/cancelled";
pub const UNKNOWN: &str = "firestore/unknown";
pub const INVALID_ARGUMENT_CODE: &str = "firestore/invalid-argument";
pub const DEADLINE_EXCEEDED: &str = "firestore/deadline-exceeded";
pub const NOT_FOUND: &str = "firestore/not-found";
pub const ALREADY_EXISTS: &str = "firestore/already-exists";
pub const PERMISSION_DENIED: &str = "firestore/permission-denied";
pub const UNAUTHENTICATED: &str = "firestore/unauthenticated";
pub const RESOURCE_EXHAUSTED: &str = "firestore/resource-exhausted";
pub const FAILED_PRECONDITION: &str = "firestore/failed-precondition";
pub const ABORTED: &str = "firestore/aborted";
pub const OUT_OF_RANGE: &str = "firestore/out-of-range";
pub const UNIMPLEMENTED: &str = "firestore/unimplemented";
pub const INTERNAL: &str = "firestore/internal";
pub const UNAVAILABLE: &str = "firestore/unavailable";
pub const DATA_LOSS: &str = "firestore/data-loss";

pub(crate) type Object = Map<String, JsonValue>;

pub fn invalid_argument(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

pub fn invalid_response(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_RESPONSE, message)
}

pub fn invalid_data(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_DATA, message)
}

pub fn emulator_base(host: Option<&str>) -> String {
    format!("http://{}:{EMULATOR_PORT}", host.unwrap_or("127.0.0.1"))
}

pub fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub(crate) fn encode_path(segments: &[String]) -> String {
    segments
        .iter()
        .map(|segment| encode_segment(segment))
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathKind {
    Document,
    Collection,
}

fn split_path(path: &str, kind: PathKind) -> Result<Vec<String>, FirebaseError> {
    let segments: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .map(str::to_owned)
        .collect();
    for segment in &segments {
        if segment.is_empty() {
            return Err(invalid_argument(format!(
                "the path `{path}` has an empty segment"
            )));
        }
        if segment == "." || segment == ".." {
            return Err(invalid_argument(format!(
                "the path `{path}` uses `.` or `..`; Firestore ids cannot"
            )));
        }
    }
    let even = segments.len().is_multiple_of(2);
    let fits = match kind {
        PathKind::Document => even,
        PathKind::Collection => !even,
    };
    if !fits {
        return Err(invalid_argument(match kind {
            PathKind::Document => format!(
                "not a document path: `{path}` must name collection/document pairs (an even segment count)"
            ),
            PathKind::Collection => format!(
                "not a collection path: `{path}` must name collections (an odd segment count)"
            ),
        }));
    }
    Ok(segments)
}

pub fn split_doc_path(path: &str) -> Result<Vec<String>, FirebaseError> {
    split_path(path, PathKind::Document)
}

pub fn split_collection_path(path: &str) -> Result<Vec<String>, FirebaseError> {
    split_path(path, PathKind::Collection)
}

pub(crate) fn path_from_name(name: Option<&str>) -> Result<Vec<String>, FirebaseError> {
    let path: Vec<String> = name
        .unwrap_or_default()
        .split('/')
        .skip(5)
        .map(str::to_owned)
        .collect();
    if path.is_empty() || !path.len().is_multiple_of(2) {
        return Err(invalid_response("the document answered without a name"));
    }
    Ok(path)
}

pub fn parse_body(text: &str) -> Result<JsonValue, FirebaseError> {
    serde_json::from_str(text)
        .map_err(|_| invalid_response("the server sent a body that is not JSON"))
}

pub fn parse_stream(what: &str, status: u16, text: &str) -> Result<Vec<Object>, FirebaseError> {
    let JsonValue::Array(items) = parse_body(text)? else {
        return Err(invalid_response(format!(
            "the {what} response is not an array"
        )));
    };
    if let Some(failure) = items.iter().find(|item| item["error"].is_object()) {
        return Err(error_for_response(status, &failure.to_string()));
    }
    Ok(items
        .into_iter()
        .filter_map(|item| match item {
            JsonValue::Object(item) => Some(item),
            _ => None,
        })
        .collect())
}

pub fn ensure_ok(response: HttpResponse) -> Result<HttpResponse, FirebaseError> {
    if (200..300).contains(&response.status()) {
        return Ok(response);
    }
    Err(error_for_response(response.status(), &response.text()))
}

fn canonical_client_code(canonical: &str) -> Option<&'static str> {
    Some(match canonical {
        "CANCELLED" => CANCELLED,
        "UNKNOWN" => UNKNOWN,
        "INVALID_ARGUMENT" => INVALID_ARGUMENT_CODE,
        "DEADLINE_EXCEEDED" => DEADLINE_EXCEEDED,
        "NOT_FOUND" => NOT_FOUND,
        "ALREADY_EXISTS" => ALREADY_EXISTS,
        "PERMISSION_DENIED" => PERMISSION_DENIED,
        "UNAUTHENTICATED" => UNAUTHENTICATED,
        "RESOURCE_EXHAUSTED" => RESOURCE_EXHAUSTED,
        "FAILED_PRECONDITION" => FAILED_PRECONDITION,
        "ABORTED" => ABORTED,
        "OUT_OF_RANGE" => OUT_OF_RANGE,
        "UNIMPLEMENTED" => UNIMPLEMENTED,
        "INTERNAL" => INTERNAL,
        "UNAVAILABLE" => UNAVAILABLE,
        "DATA_LOSS" => DATA_LOSS,
        _ => return None,
    })
}

fn client_code_for_status(status: u16) -> &'static str {
    match status {
        400 => INVALID_ARGUMENT_CODE,
        401 => UNAUTHENTICATED,
        403 => PERMISSION_DENIED,
        404 => NOT_FOUND,
        409 => ABORTED,
        429 => RESOURCE_EXHAUSTED,
        499 => CANCELLED,
        500 => INTERNAL,
        501 => UNIMPLEMENTED,
        503 => UNAVAILABLE,
        504 => DEADLINE_EXCEEDED,
        _ => UNKNOWN,
    }
}

fn error_body(text: &str) -> JsonValue {
    let items = match serde_json::from_str(text).unwrap_or(JsonValue::Null) {
        JsonValue::Array(items) => items,
        item => vec![item],
    };
    items
        .iter()
        .map(|item| &item["error"])
        .find(|error| error.is_object())
        .cloned()
        .unwrap_or_default()
}

pub fn error_for_response(status: u16, text: &str) -> FirebaseError {
    let error = error_body(text);
    let code = match error["status"].as_str() {
        Some(canonical) => canonical_client_code(canonical).unwrap_or(UNKNOWN),
        None => client_code_for_status(status),
    };
    let message = error["message"]
        .as_str()
        .unwrap_or("the server refused the request");
    FirebaseError::new(code, format!("{message} ({status})"))
}

pub(crate) fn is_missing_document(response: &HttpResponse) -> bool {
    if response.status() != 404 {
        return false;
    }
    let error = error_body(&response.text());
    let message = error["message"].as_str().unwrap_or_default();
    !(message.to_lowercase().contains("database") && message.contains("does not exist"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_encode_like_encode_uri_component() {
        assert_eq!(encode_segment("a b/ü"), "a%20b%2F%C3%BC");
        assert_eq!(encode_segment("(default)"), "(default)");
    }

    #[test]
    fn paths_need_the_right_number_of_segments() {
        assert_eq!(split_doc_path("/a/b/").unwrap(), ["a", "b"]);
        assert_eq!(split_doc_path("a").unwrap_err().code, INVALID_ARGUMENT);
        assert_eq!(
            split_collection_path("a/b").unwrap_err().code,
            INVALID_ARGUMENT
        );
        assert_eq!(split_doc_path("a//b/c").unwrap_err().code, INVALID_ARGUMENT);
        assert_eq!(split_doc_path("a/..").unwrap_err().code, INVALID_ARGUMENT);
    }
}
