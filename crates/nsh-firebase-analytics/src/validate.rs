use serde_json::Value as JsonValue;

use nsh_firebase_core::{FirebaseError, error::INVALID_ARGUMENT};

const RESERVED_EVENT_NAMES: [&str; 30] = [
    "ad_activeview",
    "ad_click",
    "ad_exposure",
    "ad_query",
    "ad_reward",
    "adunit_exposure",
    "app_background",
    "app_clear_data",
    "app_remove",
    "app_store_refund",
    "app_store_subscription_cancel",
    "app_store_subscription_convert",
    "app_store_subscription_renew",
    "app_update",
    "app_upgrade",
    "dynamic_link_app_open",
    "dynamic_link_app_update",
    "dynamic_link_first_open",
    "error",
    "first_open",
    "first_visit",
    "in_app_purchase",
    "notification_dismiss",
    "notification_foreground",
    "notification_open",
    "notification_receive",
    "os_update",
    "session_start",
    "session_start_with_rollout",
    "user_engagement",
];

const MAX_USER_PROPERTY_NAME: usize = 24;

const RESERVED_EVENT_NAME_PREFIXES: [&str; 3] = ["firebase_", "google_", "ga_"];

fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    let rest = chars.count();
    rest < 40
        && name[1..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn invalid(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

pub fn validate_event_name(name: &str) -> Result<(), FirebaseError> {
    if RESERVED_EVENT_NAMES.contains(&name) {
        return Err(invalid(format!(
            "logEvent: the event name '{name}' is reserved and can not be used"
        )));
    }
    if RESERVED_EVENT_NAME_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        return Err(invalid(format!(
            "logEvent: the event name '{name}' uses a reserved prefix and can not be used"
        )));
    }
    if !is_valid_identifier(name) {
        return Err(invalid(format!(
            "logEvent: invalid event name '{name}'. Names must start with an alphabetic \
             character and contain 1 to 40 alphanumeric characters or underscores"
        )));
    }
    Ok(())
}

pub fn validate_params(params: Option<&JsonValue>) -> Result<(), FirebaseError> {
    let Some(params) = params else {
        return Ok(());
    };
    let object = params
        .as_object()
        .ok_or_else(|| invalid("logEvent: params expected an object value"))?;
    for (key, value) in object {
        if !is_valid_identifier(key) {
            return Err(invalid(format!(
                "logEvent: invalid param name '{key}'. Names must start with an alphabetic \
                 character and contain 1 to 40 alphanumeric characters or underscores"
            )));
        }
        if key == "items" {
            validate_items(value)?;
        } else if !is_scalar(value) {
            return Err(invalid(format!(
                "logEvent: the param '{key}' must be a string, number or boolean"
            )));
        }
    }
    Ok(())
}

fn is_scalar(value: &JsonValue) -> bool {
    value.is_string() || value.is_number() || value.is_boolean()
}

fn is_item(value: &JsonValue) -> bool {
    value.as_object().is_some_and(|item| {
        item.iter()
            .all(|(key, value)| is_valid_identifier(key) && is_scalar(value))
    })
}

fn validate_items(value: &JsonValue) -> Result<(), FirebaseError> {
    let items = value
        .as_array()
        .is_some_and(|items| items.iter().all(is_item));
    if items {
        Ok(())
    } else {
        Err(invalid(
            "logEvent: the param 'items' must be a list of objects of strings, numbers and booleans",
        ))
    }
}

pub fn validate_user_property(key: &str, value: &JsonValue) -> Result<(), FirebaseError> {
    if key.starts_with("google_") || key.starts_with("firebase_") {
        return Err(invalid(format!(
            "setUserProperty: the property name '{key}' uses a reserved prefix and can not be used"
        )));
    }
    if !is_valid_identifier(key) || key.len() > MAX_USER_PROPERTY_NAME {
        return Err(invalid(format!(
            "setUserProperty: invalid property name '{key}'. Names must start with an alphabetic \
             character and contain 1 to {MAX_USER_PROPERTY_NAME} alphanumeric characters or underscores"
        )));
    }
    if !value.is_null() && !is_scalar(value) {
        return Err(invalid(format!(
            "setUserProperty: the value of '{key}' must be a string, number, boolean or null"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ordinary_names_pass() {
        for name in ["level_up", "screen_view", "a", "X2_y"] {
            assert!(validate_event_name(name).is_ok(), "{name} must pass");
        }
    }

    #[test]
    fn reserved_names_and_prefixes_fail() {
        assert_eq!(
            validate_event_name("session_start").unwrap_err().code,
            INVALID_ARGUMENT
        );
        for name in ["firebase_screen", "google_foo", "ga_bar"] {
            assert!(validate_event_name(name).is_err(), "{name} must fail");
        }
    }

    #[test]
    fn malformed_names_fail() {
        for name in [
            "",
            "1start",
            "_under",
            "has space",
            "with-dash",
            &"a".repeat(41),
        ] {
            assert!(validate_event_name(name).is_err(), "{name} must fail");
        }
        assert!(validate_event_name(&"a".repeat(40)).is_ok());
    }

    #[test]
    fn params_must_be_an_object_of_primitives() {
        assert!(validate_params(None).is_ok());
        assert!(validate_params(Some(&json!({"level": 3, "hard": true, "tag": "x"}))).is_ok());
        assert!(validate_params(Some(&json!([1]))).is_err());
        assert!(validate_params(Some(&json!({"nested": {"a": 1}}))).is_err());
        assert!(validate_params(Some(&json!({"bad key": 1}))).is_err());
        assert!(validate_params(Some(&json!({"nothing": null}))).is_err());
    }

    #[test]
    fn user_property_keys_and_values_are_checked() {
        assert!(validate_user_property("difficulty", &json!("hard")).is_ok());
        assert!(validate_user_property("ga_x", &json!("hard")).is_ok());
        assert!(validate_user_property("google_secret", &json!("x")).is_err());
        assert!(validate_user_property("1bad", &json!("x")).is_err());
        assert!(validate_user_property("difficulty", &json!({"deep": 1})).is_err());
    }

    #[test]
    fn items_are_a_list_of_flat_objects() {
        let items = json!({ "items": [{ "item_id": "sku-1", "price": 9.5, "quantity": 2 }] });
        assert!(validate_params(Some(&items)).is_ok());
        for bad in [
            json!({ "items": "sku-1" }),
            json!({ "items": ["sku-1"] }),
            json!({ "items": [{ "nested": {} }] }),
            json!({ "items": [{ "bad key": 1 }] }),
            json!({ "others": [{ "item_id": "sku-1" }] }),
        ] {
            assert!(validate_params(Some(&bad)).is_err(), "{bad} must fail");
        }
    }

    #[test]
    fn a_user_property_name_has_at_most_24_characters_and_null_clears_it() {
        assert!(validate_user_property(&"a".repeat(24), &json!("x")).is_ok());
        assert!(validate_user_property(&"a".repeat(25), &json!("x")).is_err());
        assert!(validate_user_property("firebase_x", &json!("x")).is_err());
        assert!(validate_user_property("difficulty", &JsonValue::Null).is_ok());
    }
}
