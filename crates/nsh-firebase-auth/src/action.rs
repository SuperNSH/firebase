use std::collections::HashMap;

use nsh_firebase_core::FirebaseError;
use serde_json::{Map, Value as JsonValue, json};

use crate::{
    constants::ActionCodeOperation,
    error::{
        INVALID_CONTINUE_URI, INVALID_RESPONSE, MISSING_ANDROID_PACKAGE_NAME, MISSING_IOS_BUNDLE_ID,
    },
    mfa::{MultiFactorInfo, factor_of},
    wire::text_of,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionCodeSettings {
    pub url: String,
    pub handle_code_in_app: bool,
    pub android: Option<AndroidActionCodeSettings>,
    pub ios_bundle_id: Option<String>,
    pub dynamic_link_domain: Option<String>,
    pub link_domain: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AndroidActionCodeSettings {
    pub package_name: String,
    pub install_app: bool,
    pub minimum_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionCodeInfo {
    pub operation: ActionCodeOperation,
    pub email: Option<String>,
    pub previous_email: Option<String>,
    pub multi_factor_info: Option<MultiFactorInfo>,
}

impl ActionCodeInfo {
    pub(crate) fn of(reply: &JsonValue) -> Result<Self, FirebaseError> {
        let operation = text_of(reply, "requestType")
            .and_then(|name| ActionCodeOperation::named(&name))
            .ok_or_else(|| {
                FirebaseError::new(INVALID_RESPONSE, "the reply names no known action")
            })?;
        let (email, previous) = if operation == ActionCodeOperation::VerifyAndChangeEmail {
            ("newEmail", "email")
        } else {
            ("email", "newEmail")
        };
        Ok(Self {
            operation,
            email: text_of(reply, email),
            previous_email: text_of(reply, previous),
            multi_factor_info: reply.get("mfaInfo").and_then(factor_of),
        })
    }
}

pub(crate) fn settings_body(
    settings: Option<&ActionCodeSettings>,
) -> Result<JsonValue, FirebaseError> {
    let Some(settings) = settings else {
        return Ok(json!({}));
    };
    let refuse = |code, message: &str| Err(FirebaseError::new(code, message));
    if settings.url.is_empty() {
        return refuse(INVALID_CONTINUE_URI, "the action code settings need a url");
    }
    if settings.ios_bundle_id.as_deref() == Some("") {
        return refuse(
            MISSING_IOS_BUNDLE_ID,
            "the action code settings need an iOS bundle id",
        );
    }
    let mut body = Map::new();
    let mut put = |name: &str, value: JsonValue| body.insert(name.to_owned(), value);
    put("continueUrl", json!(settings.url));
    put("canHandleCodeInApp", json!(settings.handle_code_in_app));
    let optional = [
        ("dynamicLinkDomain", &settings.dynamic_link_domain),
        ("linkDomain", &settings.link_domain),
        ("iOSBundleId", &settings.ios_bundle_id),
    ];
    for (name, value) in optional {
        if let Some(value) = value {
            put(name, json!(value));
        }
    }
    if let Some(android) = &settings.android {
        if android.package_name.is_empty() {
            return refuse(
                MISSING_ANDROID_PACKAGE_NAME,
                "the action code settings need an Android package name",
            );
        }
        put("androidPackageName", json!(android.package_name));
        put("androidInstallApp", json!(android.install_app));
        if let Some(version) = &android.minimum_version {
            put("androidMinimumVersionCode", json!(version));
        }
    }
    Ok(JsonValue::Object(body))
}

#[derive(Clone, PartialEq, Eq)]
pub struct ActionCodeUrl {
    pub api_key: String,
    pub code: String,
    pub operation: ActionCodeOperation,
    pub continue_url: Option<String>,
    pub language_code: Option<String>,
    pub tenant_id: Option<String>,
}

impl std::fmt::Debug for ActionCodeUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionCodeUrl")
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}

impl ActionCodeUrl {
    pub fn parse_link(link: &str) -> Option<Self> {
        let mut fields = query_of(&inner_link(link)?)?;
        let mut take = |name: &str| fields.remove(name).filter(|value| !value.is_empty());
        Some(Self {
            api_key: take("apiKey")?,
            code: take("oobCode")?,
            operation: ActionCodeOperation::of_mode(&take("mode")?)?,
            continue_url: take("continueUrl"),
            language_code: take("lang"),
            tenant_id: take("tenantId"),
        })
    }
}

pub fn parse_action_code_url(link: &str) -> Option<ActionCodeUrl> {
    ActionCodeUrl::parse_link(link)
}

fn inner_link(url: &str) -> Option<String> {
    let outer = query_of(url)?;
    let field = |of: &HashMap<String, String>, name: &str| {
        of.get(name).filter(|value| !value.is_empty()).cloned()
    };
    let link = field(&outer, "link");
    let deep = match &link {
        Some(link) => field(&query_of(link)?, "deep_link_id"),
        None => None,
    };
    let ios_deep = field(&outer, "deep_link_id");
    let ios_link = match &ios_deep {
        Some(deep) => field(&query_of(deep)?, "link"),
        None => None,
    };
    ios_link
        .or(ios_deep)
        .or(deep)
        .or(link)
        .or_else(|| Some(url.to_owned()))
}

fn query_of(url: &str) -> Option<HashMap<String, String>> {
    let Some((_, query)) = url.split_once('?') else {
        return Some(HashMap::new());
    };
    let query = query.split('#').next().unwrap_or_default();
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            Some((
                percent_decode(name)?,
                percent_decode(&value.replace('+', " "))?,
            ))
        })
        .collect()
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = char::from(rest.next()?).to_digit(16)?;
        let low = char::from(rest.next()?).to_digit(16)?;
        bytes.push((high * 16 + low) as u8);
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_link_is_read_through_its_wrappers() {
        let link = "https://demo-nsh.test/a?mode=signIn&oobCode=code&apiKey=key&lang=fr&tenantId=t";
        let wrapped = format!(
            "https://demo.page.link/?link={}",
            crate::wire::form_encode(link)
        );
        for link in [link, &wrapped] {
            let url = parse_action_code_url(link).unwrap();
            assert_eq!(url.operation, ActionCodeOperation::EmailSignin);
            assert_eq!(url.code, "code");
            assert_eq!(url.language_code.as_deref(), Some("fr"));
            assert_eq!(url.tenant_id.as_deref(), Some("t"));
        }
        for bad in [
            "nope",
            "https://x.test/?mode=signIn",
            "https://x.test/?a=%zz",
        ] {
            assert!(parse_action_code_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn settings_become_the_fields_of_the_request() {
        let settings = ActionCodeSettings {
            url: "https://demo-nsh.test/done".to_owned(),
            handle_code_in_app: true,
            android: Some(AndroidActionCodeSettings {
                package_name: "dev.nsh".to_owned(),
                install_app: true,
                minimum_version: Some("12".to_owned()),
            }),
            ios_bundle_id: Some("dev.nsh".to_owned()),
            dynamic_link_domain: None,
            link_domain: Some("demo-nsh.test".to_owned()),
        };
        assert_eq!(
            settings_body(Some(&settings)).unwrap(),
            json!({
                "continueUrl": "https://demo-nsh.test/done",
                "canHandleCodeInApp": true,
                "linkDomain": "demo-nsh.test",
                "iOSBundleId": "dev.nsh",
                "androidPackageName": "dev.nsh",
                "androidInstallApp": true,
                "androidMinimumVersionCode": "12",
            })
        );
        let bare = settings_body(Some(&ActionCodeSettings::default()));
        assert_eq!(bare.unwrap_err().code, "auth/invalid-continue-uri");
    }

    #[test]
    fn a_changed_email_names_the_new_and_the_previous_address() {
        let info = ActionCodeInfo::of(&json!({
            "requestType": "VERIFY_AND_CHANGE_EMAIL",
            "email": "old@x.test",
            "newEmail": "new@x.test",
        }))
        .unwrap();
        assert_eq!(info.email.as_deref(), Some("new@x.test"));
        assert_eq!(info.previous_email.as_deref(), Some("old@x.test"));
    }
}
