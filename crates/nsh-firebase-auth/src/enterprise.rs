use nsh_firebase_core::{
    FirebaseError, is_native_supported,
    wire::WireCall,
    wire_gen::{AuthRecaptcha, AuthRecaptchaArgs},
};
use serde_json::{Value as JsonValue, json};

use crate::{
    auth::Auth,
    error::MISSING_RECAPTCHA_TOKEN,
    web,
    wire::{list_of, text_of},
};

pub(crate) struct Action {
    name: &'static str,
    field: &'static str,
}

pub(crate) fn action_of(operation: &str, body: &JsonValue) -> Option<Action> {
    let (name, field) = match operation {
        "accounts:signInWithPassword" => ("signInWithPassword", "captchaResponse"),
        "accounts:signUp" if body.get("password").is_some() => {
            ("signUpPassword", "captchaResponse")
        }
        "accounts:sendOobCode" => ("getOobCode", "captchaResp"),
        _ => return None,
    };
    Some(Action { name, field })
}

pub(crate) async fn can_solve() -> bool {
    is_native_supported(AuthRecaptcha::NAME).await
}

pub(crate) async fn add_token(
    body: &mut JsonValue,
    site_key: &str,
    action: &Action,
) -> Result<(), FirebaseError> {
    let args = AuthRecaptchaArgs {
        site_key: site_key.to_owned(),
        action: Some(action.name.to_owned()),
        enterprise: Some(true),
    };
    body[action.field] = json!(web::recaptcha(&args).await?.token);
    body["clientType"] = json!("CLIENT_TYPE_WEB");
    body["recaptchaVersion"] = json!("RECAPTCHA_ENTERPRISE");
    Ok(())
}

pub(crate) struct Config {
    pub site_key: Option<String>,
    pub password_checked: bool,
    pub password_enforced: bool,
    pub others_enforced: bool,
}

impl Auth {
    pub(crate) async fn enterprise_config(&self) -> Result<Config, FirebaseError> {
        let query = [
            ("clientType", "CLIENT_TYPE_WEB"),
            ("version", "RECAPTCHA_ENTERPRISE"),
        ];
        let reply = self.get("v2", "recaptchaConfig", &query).await?;
        let mut config = Config {
            site_key: text_of(&reply, "recaptchaKey")
                .and_then(|key| key.rsplit('/').next().map(str::to_owned))
                .filter(|key| !key.is_empty()),
            password_checked: false,
            password_enforced: false,
            others_enforced: false,
        };
        for state in list_of(&reply, "recaptchaEnforcementState") {
            let Some(provider) = text_of(state, "provider") else {
                continue;
            };
            let level = text_of(state, "enforcementState");
            let enforced = level.as_deref() == Some("ENFORCE");
            if provider == "EMAIL_PASSWORD_PROVIDER" {
                config.password_enforced = enforced;
                config.password_checked = enforced || level.as_deref() == Some("AUDIT");
            } else {
                config.others_enforced |= enforced;
            }
        }
        Ok(config)
    }

    pub async fn initialize_recaptcha_config(&self) -> Result<(), FirebaseError> {
        let config = self.enterprise_config().await?;
        let solvable = can_solve().await && config.site_key.is_some();
        if config.others_enforced || (config.password_enforced && !solvable) {
            return Err(FirebaseError::new(
                MISSING_RECAPTCHA_TOKEN,
                "the project enforces reCAPTCHA Enterprise, whose tokens this app cannot make",
            ));
        }
        if solvable && config.password_checked {
            self.keep_recaptcha_key(config.site_key);
        }
        Ok(())
    }
}
