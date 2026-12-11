use std::fmt;

use nsh_core::time::unix_ms;
use serde_json::{Value as JsonValue, json};

use crate::{
    auth::REFRESH_MARGIN_MS,
    mfa::{MultiFactorInfo, factors_of},
    wire::{WireSession, claims_of, list_of, text_of},
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserInfo {
    pub provider_id: String,
    pub uid: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub phone_number: Option<String>,
    pub photo_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserMetadata {
    pub creation_time: Option<String>,
    pub last_sign_in_time: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct AuthUser {
    pub uid: String,
    pub email: Option<String>,
    pub is_anonymous: bool,
    pub id_token: String,
    pub refresh_token: String,
    pub expires_at_ms: u64,
    pub next_refresh_at_ms: u64,
    pub display_name: Option<String>,
    pub photo_url: Option<String>,
    pub phone_number: Option<String>,
    pub email_verified: bool,
    pub tenant_id: Option<String>,
    pub provider_data: Vec<UserInfo>,
    pub metadata: UserMetadata,
    pub enrolled_factors: Vec<MultiFactorInfo>,
}

impl fmt::Debug for AuthUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthUser")
            .field("uid", &self.uid)
            .field("is_anonymous", &self.is_anonymous)
            .finish_non_exhaustive()
    }
}

impl AuthUser {
    pub fn to_json(&self) -> JsonValue {
        let mut record = crate::store::record_of(self);
        if let JsonValue::Object(fields) = &mut record {
            fields.remove("idToken");
            fields.remove("refreshToken");
            fields.remove("v");
        }
        record
    }

    pub(crate) fn take_tokens(&mut self, tokens: WireSession) {
        self.expires_at_ms = now_ms().saturating_add(tokens.expires_in_secs.saturating_mul(1000));
        self.next_refresh_at_ms = self.expires_at_ms.saturating_sub(REFRESH_MARGIN_MS);
        self.id_token = tokens.id_token;
        if !tokens.refresh_token.is_empty() {
            self.refresh_token = tokens.refresh_token;
        }
    }

    pub(crate) fn from_token(id_token: &str) -> Self {
        let claims = claims_of(id_token).unwrap_or_default();
        Self {
            display_name: text_of(&claims, "name"),
            photo_url: text_of(&claims, "picture"),
            phone_number: text_of(&claims, "phone_number"),
            email: text_of(&claims, "email"),
            email_verified: claims.get("email_verified") == Some(&JsonValue::Bool(true)),
            tenant_id: claims
                .get("firebase")
                .and_then(|firebase| text_of(firebase, "tenant")),
            ..Self::default()
        }
    }

    pub(crate) fn take_account(&mut self, account: &JsonValue) {
        self.provider_data = list_of(account, "providerUserInfo")
            .filter_map(provider_info)
            .collect();
        self.email = text_of(account, "email");
        self.display_name = text_of(account, "displayName");
        self.photo_url = text_of(account, "photoUrl");
        self.phone_number = text_of(account, "phoneNumber");
        self.email_verified = account.get("emailVerified") == Some(&JsonValue::Bool(true));
        self.tenant_id = text_of(account, "tenantId").or_else(|| self.tenant_id.take());
        self.metadata = UserMetadata {
            creation_time: account.get("createdAt").and_then(iso_of),
            last_sign_in_time: account.get("lastLoginAt").and_then(iso_of),
        };
        self.enrolled_factors = factors_of(account);
        let unnamed = self.email.is_none() || account.get("passwordHash").is_none();
        self.is_anonymous = self.is_anonymous && unnamed && self.provider_data.is_empty();
    }
}

fn provider_info(info: &JsonValue) -> Option<UserInfo> {
    Some(UserInfo {
        provider_id: text_of(info, "providerId")?,
        uid: text_of(info, "rawId").unwrap_or_default(),
        display_name: text_of(info, "displayName"),
        email: text_of(info, "email"),
        phone_number: text_of(info, "phoneNumber"),
        photo_url: text_of(info, "photoUrl"),
    })
}

#[derive(Clone, PartialEq)]
pub struct IdTokenResult {
    pub token: String,
    pub claims: JsonValue,
    pub auth_time: String,
    pub issued_at_time: String,
    pub expiration_time: String,
    pub sign_in_provider: Option<String>,
    pub sign_in_second_factor: Option<String>,
}

impl fmt::Debug for IdTokenResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdTokenResult")
            .field("sign_in_provider", &self.sign_in_provider)
            .finish_non_exhaustive()
    }
}

impl IdTokenResult {
    pub(crate) fn of(token: String) -> Self {
        let claims = claims_of(&token).unwrap_or_else(|| json!({}));
        let time = |name: &str| {
            let seconds = claims.get(name).and_then(number_of);
            seconds
                .and_then(|seconds| iso_time(seconds * 1000.0))
                .unwrap_or_default()
        };
        let firebase = |name: &str| claims.get("firebase").and_then(|held| text_of(held, name));
        Self {
            auth_time: time("auth_time"),
            issued_at_time: time("iat"),
            expiration_time: time("exp"),
            sign_in_provider: firebase("sign_in_provider"),
            sign_in_second_factor: firebase("sign_in_second_factor"),
            token,
            claims,
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    unix_ms().max(0.0) as u64
}

fn number_of(value: &JsonValue) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn iso_of(value: &JsonValue) -> Option<String> {
    iso_time(number_of(value)?)
}

const LATEST_MS: f64 = 253_402_300_799_999.0;

pub(crate) fn iso_time(ms: f64) -> Option<String> {
    if !(0.0..=LATEST_MS).contains(&ms) {
        return None;
    }
    let ms = ms as u64;
    let (seconds, millis) = (ms / 1000, ms % 1000);
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = date_of(days);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    ))
}

fn date_of(days_since_1970: u64) -> (u64, u64, u64) {
    let days = days_since_1970 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_iso_strings_in_utc() {
        let times = [
            (0.0, "1970-01-01T00:00:00.000Z"),
            (951_782_400_000.0, "2000-02-29T00:00:00.000Z"),
            (1_767_258_000_123.0, "2026-01-01T09:00:00.123Z"),
            (4_107_542_399_999.0, "2100-02-28T23:59:59.999Z"),
        ];
        for (ms, text) in times {
            assert_eq!(iso_time(ms).as_deref(), Some(text));
        }
        assert_eq!(iso_time(-1.0), None);
        assert_eq!(iso_time(f64::NAN), None);
    }

    #[test]
    fn debug_output_and_json_of_a_user_hold_no_token() {
        let user = AuthUser {
            uid: "u1".to_owned(),
            id_token: "secret-id".to_owned(),
            refresh_token: "secret-refresh".to_owned(),
            ..AuthUser::default()
        };
        for text in [format!("{user:?}"), user.to_json().to_string()] {
            assert!(text.contains("u1"), "{text}");
            assert!(!text.contains("secret"), "{text}");
        }
    }
}
