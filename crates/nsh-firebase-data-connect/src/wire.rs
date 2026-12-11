use nsh_firebase_core::FirebaseError;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as JsonValue};

use crate::error::{CODEC_FAILED, DataConnectError, OTHER, UNAUTHORIZED};

const UNAUTHENTICATED: i64 = 16;

#[derive(Clone)]
pub struct ServerResponse {
    pub data: JsonValue,
    pub errors: Vec<JsonValue>,
    pub extensions: JsonValue,
}

impl ServerResponse {
    pub fn read(body: &JsonValue) -> Self {
        Self {
            data: body["data"].clone(),
            errors: body["problems"].as_array().cloned().unwrap_or_default(),
            extensions: body["extensions"].clone(),
        }
    }

    pub(crate) fn cached(data: JsonValue) -> Self {
        Self {
            data,
            errors: Vec::new(),
            extensions: JsonValue::Null,
        }
    }

    pub fn decode<Data: DeserializeOwned>(&self) -> Result<Data, DataConnectError> {
        if !self.errors.is_empty() {
            return Err(DataConnectError::partial(&self.errors, &self.data));
        }
        Data::deserialize(&self.data)
            .map_err(|_| DataConnectError::new(CODEC_FAILED, "the data could not be decoded"))
    }
}

pub fn response_for(status: u16, text: &str) -> Result<ServerResponse, FirebaseError> {
    let body: JsonValue = serde_json::from_str(text).unwrap_or_default();
    if status != 200 {
        return Err(server_error(status, &body));
    }
    if !body.is_object() {
        return Err(FirebaseError::new(
            OTHER,
            "the server's answer is not a JSON object",
        ));
    }
    Ok(ServerResponse::read(&body))
}

pub fn server_error(status: u16, body: &JsonValue) -> FirebaseError {
    let error = body.get("error").unwrap_or(body);
    let is_unauthorized = status == 402
        || error["code"].as_i64() == Some(UNAUTHENTICATED)
        || error["status"] == "UNAUTHENTICATED";
    FirebaseError::new(
        if is_unauthorized { UNAUTHORIZED } else { OTHER },
        error["message"]
            .as_str()
            .unwrap_or("the server refused the operation"),
    )
}

pub struct Operation {
    pub id: String,
    pub name: String,
    pub variables: Option<JsonValue>,
}

impl Operation {
    pub fn new(name: &str, variables: JsonValue) -> Self {
        let variables = Some(variables).filter(|variables| !variables.is_null());
        let id = match &variables {
            Some(variables) => format!("{name}::{}", sorted(variables)),
            None => name.to_owned(),
        };
        Self {
            id,
            name: name.to_owned(),
            variables,
        }
    }

    pub(crate) fn body(&self) -> JsonValue {
        let mut body = serde_json::json!({ "operationName": self.name });
        if let Some(variables) = &self.variables {
            body["variables"] = variables.clone();
        }
        body
    }
}

fn sorted(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Object(fields) => {
            let mut keys: Vec<_> = fields.keys().collect();
            keys.sort();
            keys.into_iter()
                .map(|key| (key.clone(), sorted(&fields[key])))
                .collect::<Map<_, _>>()
                .into()
        }
        JsonValue::Array(items) => items.iter().map(sorted).collect(),
        _ => value.clone(),
    }
}

pub fn user_of(token: &str) -> String {
    let payload = token.split('.').nth(1).unwrap_or_default();
    let claims: JsonValue = base64url(payload)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    claims["user_id"]
        .as_str()
        .or_else(|| claims["sub"].as_str())
        .unwrap_or("unknown")
        .to_owned()
}

fn base64url(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for character in text.trim_end_matches('=').bytes() {
        let value = match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn variables_in_another_order_are_the_same_operation() {
        let first = Operation::new("List", json!({ "a": 1, "b": { "c": 2, "d": 3 } }));
        let second = Operation::new("List", json!({ "b": { "d": 3, "c": 2 }, "a": 1 }));
        assert_eq!(first.id, second.id);
        assert_ne!(first.id, Operation::new("List", json!({ "a": 2 })).id);
        assert_eq!(Operation::new("List", JsonValue::Null).id, "List");
    }

    #[test]
    fn a_user_is_read_from_a_token_and_a_token_never_stands_for_one() {
        assert_eq!(user_of("h.eyJzdWIiOiJ1NDIifQ.s"), "u42");
        assert_eq!(user_of("h.eyJ1c2VyX2lkIjoidTcifQ.s"), "u7");
        assert_eq!(user_of("not a token"), "unknown");
    }
}
