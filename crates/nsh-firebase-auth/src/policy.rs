use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{auth::Auth, wire::text_of};

const SERVER_MINIMUM_LENGTH: u64 = 6;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasswordStrengthOptions {
    pub min_password_length: Option<u64>,
    pub max_password_length: Option<u64>,
    pub contains_lowercase_letter: Option<bool>,
    pub contains_uppercase_letter: Option<bool>,
    pub contains_numeric_character: Option<bool>,
    pub contains_non_alphanumeric_character: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasswordPolicy {
    pub custom_strength_options: PasswordStrengthOptions,
    pub allowed_non_alphanumeric_characters: String,
    pub enforcement_state: String,
    pub force_upgrade_on_signin: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasswordValidationStatus {
    pub is_valid: bool,
    pub meets_min_password_length: Option<bool>,
    pub meets_max_password_length: Option<bool>,
    pub contains_lowercase_letter: Option<bool>,
    pub contains_uppercase_letter: Option<bool>,
    pub contains_numeric_character: Option<bool>,
    pub contains_non_alphanumeric_character: Option<bool>,
    pub password_policy: PasswordPolicy,
}

impl PasswordPolicy {
    pub(crate) fn of(reply: &JsonValue) -> Self {
        let options = reply
            .get("customStrengthOptions")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let number = |name: &str| options.get(name).and_then(JsonValue::as_u64);
        let flag = |name: &str| options.get(name).and_then(JsonValue::as_bool);
        let allowed = reply
            .get("allowedNonAlphanumericCharacters")
            .and_then(JsonValue::as_array);
        let state = text_of(reply, "enforcementState")
            .filter(|state| state != "ENFORCEMENT_STATE_UNSPECIFIED");
        Self {
            custom_strength_options: PasswordStrengthOptions {
                min_password_length: number("minPasswordLength").or(Some(SERVER_MINIMUM_LENGTH)),
                max_password_length: number("maxPasswordLength"),
                contains_lowercase_letter: flag("containsLowercaseCharacter"),
                contains_uppercase_letter: flag("containsUppercaseCharacter"),
                contains_numeric_character: flag("containsNumericCharacter"),
                contains_non_alphanumeric_character: flag("containsNonAlphanumericCharacter"),
            },
            allowed_non_alphanumeric_characters: allowed
                .into_iter()
                .flatten()
                .filter_map(JsonValue::as_str)
                .collect(),
            enforcement_state: state.unwrap_or_else(|| "OFF".to_owned()),
            force_upgrade_on_signin: reply.get("forceUpgradeOnSignin")
                == Some(&JsonValue::Bool(true)),
        }
    }

    pub fn check(&self, password: &str) -> PasswordValidationStatus {
        let rules = &self.custom_strength_options;
        let length = password.encode_utf16().count() as u64;
        let has = |required: Option<bool>, test: &dyn Fn(char) -> bool| {
            required
                .filter(|required| *required)
                .map(|_| password.chars().any(test))
        };
        let mut status = PasswordValidationStatus {
            is_valid: true,
            meets_min_password_length: rules.min_password_length.map(|min| length >= min),
            meets_max_password_length: rules.max_password_length.map(|max| length <= max),
            contains_lowercase_letter: has(rules.contains_lowercase_letter, &|c| {
                c.is_ascii_lowercase()
            }),
            contains_uppercase_letter: has(rules.contains_uppercase_letter, &|c| {
                c.is_ascii_uppercase()
            }),
            contains_numeric_character: has(rules.contains_numeric_character, &|c| {
                c.is_ascii_digit()
            }),
            contains_non_alphanumeric_character: has(
                rules.contains_non_alphanumeric_character,
                &|c| self.allowed_non_alphanumeric_characters.contains(c),
            ),
            password_policy: self.clone(),
        };
        status.is_valid = ![
            status.meets_min_password_length,
            status.meets_max_password_length,
            status.contains_lowercase_letter,
            status.contains_uppercase_letter,
            status.contains_numeric_character,
            status.contains_non_alphanumeric_character,
        ]
        .contains(&Some(false));
        status
    }
}

impl Auth {
    pub async fn validate_password(
        &self,
        password: &str,
    ) -> Result<PasswordValidationStatus, FirebaseError> {
        let reply = self.get("v2", "passwordPolicy", &[]).await?;
        Ok(PasswordPolicy::of(&reply).check(password))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_checked_against_the_policy() {
        let policy = PasswordPolicy::of(&json!({
            "customStrengthOptions": {
                "minPasswordLength": 8,
                "containsUppercaseCharacter": true,
                "containsNumericCharacter": true,
                "containsNonAlphanumericCharacter": true,
            },
            "allowedNonAlphanumericCharacters": ["!", "?"],
            "enforcementState": "ENFORCEMENT_STATE_UNSPECIFIED",
        }));
        assert_eq!(policy.enforcement_state, "OFF");
        assert_eq!(policy.allowed_non_alphanumeric_characters, "!?");
        let weak = policy.check("abc");
        assert!(!weak.is_valid);
        assert_eq!(weak.meets_min_password_length, Some(false));
        assert_eq!(weak.contains_uppercase_letter, Some(false));
        assert_eq!(weak.contains_lowercase_letter, None);
        assert!(policy.check("Abcdefg1!").is_valid);
    }

    #[test]
    fn a_policy_without_rules_asks_for_six_characters() {
        let policy = PasswordPolicy::of(&json!({}));
        assert!(!policy.check("12345").is_valid);
        assert!(policy.check("123456").is_valid);
    }
}
