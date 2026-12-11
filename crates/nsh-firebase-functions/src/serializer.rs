use serde_json::{Map, Value as JsonValue, json};

use crate::wire::{FAILED_TO_PARSE_WRAPPED_NUMBER, FunctionsError};

const INT64: &str = "type.googleapis.com/google.protobuf.Int64Value";
const UINT64: &str = "type.googleapis.com/google.protobuf.UInt64Value";
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

pub fn encode(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Number(number) => {
            if let Some(integer) = number.as_i64()
                && integer.unsigned_abs() > MAX_SAFE_INTEGER
            {
                return json!({ "@type": INT64, "value": integer.to_string() });
            }
            match number.as_u64() {
                Some(integer) if integer > MAX_SAFE_INTEGER => {
                    json!({ "@type": UINT64, "value": integer.to_string() })
                }
                _ => value.clone(),
            }
        }
        JsonValue::Array(items) => items.iter().map(encode).collect(),
        JsonValue::Object(fields) => fields
            .iter()
            .map(|(key, item)| (key.clone(), encode(item)))
            .collect::<Map<_, _>>()
            .into(),
        _ => value.clone(),
    }
}

pub fn decode(value: &JsonValue) -> Result<JsonValue, FunctionsError> {
    match value {
        JsonValue::Array(items) => items.iter().map(decode).collect(),
        JsonValue::Object(fields) => match fields.get("@type").and_then(JsonValue::as_str) {
            Some(INT64 | UINT64) => decode_integer(fields.get("value")),
            _ => fields
                .iter()
                .map(|(key, item)| Ok((key.clone(), decode(item)?)))
                .collect::<Result<Map<_, _>, _>>()
                .map(JsonValue::Object),
        },
        _ => Ok(value.clone()),
    }
}

fn decode_integer(value: Option<&JsonValue>) -> Result<JsonValue, FunctionsError> {
    let text = match value {
        Some(JsonValue::String(text)) => text.clone(),
        Some(JsonValue::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    text.parse::<i64>()
        .map(JsonValue::from)
        .or_else(|_| text.parse::<u64>().map(JsonValue::from))
        .map_err(|_| {
            FunctionsError::new(
                FAILED_TO_PARSE_WRAPPED_NUMBER,
                "the function sent an integer that cannot be read",
            )
        })
}
