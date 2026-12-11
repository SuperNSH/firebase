use std::{collections::BTreeMap, time::Duration};

use nsh_firebase_core::{FirebaseError, error::INVALID_ARGUMENT};
use serde_json::Value as JsonValue;

const MAX_SIGNALS: usize = 100;
const MAX_SIGNAL_KEY_LENGTH: usize = 250;
const MAX_SIGNAL_VALUE_LENGTH: usize = 500;
const DEFAULT_FETCH_TIMEOUT: Duration = Duration::from_secs(60);

pub type CustomSignals = BTreeMap<String, JsonValue>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteConfigSettings {
    pub minimum_fetch_interval: Duration,
    pub fetch_timeout: Duration,
}

impl Default for RemoteConfigSettings {
    fn default() -> Self {
        Self {
            minimum_fetch_interval: Duration::from_secs(12 * 60 * 60),
            fetch_timeout: DEFAULT_FETCH_TIMEOUT,
        }
    }
}

impl RemoteConfigSettings {
    pub(crate) fn normalized(mut self) -> Self {
        if self.fetch_timeout.is_zero() {
            self.fetch_timeout = DEFAULT_FETCH_TIMEOUT;
        }
        self
    }
}

fn invalid(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

pub(crate) fn validate_key(key: &str) -> Result<(), FirebaseError> {
    if key.is_empty() {
        return Err(invalid("the key is empty"));
    }
    Ok(())
}

pub(crate) fn validated_defaults(
    defaults: &JsonValue,
) -> Result<BTreeMap<String, JsonValue>, FirebaseError> {
    let object = defaults
        .as_object()
        .ok_or_else(|| invalid("defaults is not an object"))?;
    for (key, value) in object {
        if !value.is_string() && !value.is_number() && !value.is_boolean() {
            return Err(invalid(format!(
                "defaults.{key} is not a string, number or boolean"
            )));
        }
    }
    Ok(object.clone().into_iter().collect())
}

pub(crate) fn value_string(value: &JsonValue) -> String {
    match value {
        JsonValue::String(text) => text.clone(),
        JsonValue::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() => float.to_string(),
            _ => number.to_string(),
        },
        JsonValue::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn validate_signals(signals: &CustomSignals) -> Result<(), FirebaseError> {
    for (key, value) in signals {
        if !value.is_null() && !value.is_string() && !value.is_number() {
            return Err(invalid(format!(
                "the custom signal {key} is not a string, number or null"
            )));
        }
        if key.chars().count() > MAX_SIGNAL_KEY_LENGTH {
            return Err(invalid(format!(
                "a custom signal key is longer than {MAX_SIGNAL_KEY_LENGTH} characters"
            )));
        }
        let length = value.as_str().map_or(0, |text| text.chars().count());
        if length > MAX_SIGNAL_VALUE_LENGTH {
            return Err(invalid(format!(
                "the custom signal {key} is longer than {MAX_SIGNAL_VALUE_LENGTH} characters"
            )));
        }
    }
    Ok(())
}

pub(crate) fn merge_signals(
    stored: &BTreeMap<String, String>,
    changes: &CustomSignals,
) -> Result<BTreeMap<String, String>, FirebaseError> {
    let mut merged = stored.clone();
    for (key, value) in changes {
        if value.is_null() {
            merged.remove(key);
        } else {
            merged.insert(key.clone(), value_string(value));
        }
    }
    if merged.len() > MAX_SIGNALS {
        return Err(invalid(format!(
            "there are more than {MAX_SIGNALS} custom signals"
        )));
    }
    Ok(merged)
}
