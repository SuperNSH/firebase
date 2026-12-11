use std::fmt;

use nsh_core::prelude::app_url;
use nsh_firebase_core::{
    FirebaseError,
    app::DEFAULT_APP,
    call, default_host, get_app,
    wire_gen::{
        AuthOpenSession, AuthOpenSessionArgs, AuthRecaptcha, AuthRecaptchaArgs, AuthRecaptchaReply,
    },
};
use serde_json::{Value as JsonValue, json};

use crate::{
    auth::{Auth, get_auth},
    credentials::AuthCredential,
    error::{INVALID_RESPONSE, MISSING_CONTINUE_URI},
    providers::FederatedAuthProvider,
    wire::text_of,
};

const CALLBACK_PATH: &str = "/__/nsh-firebase/callback";

pub async fn recaptcha(args: &AuthRecaptchaArgs) -> Result<AuthRecaptchaReply, FirebaseError> {
    call::<AuthRecaptcha>(&*default_host(), args).await
}

#[derive(Clone, PartialEq, Eq)]
pub struct IdpResponse {
    pub provider_id: String,
    pub request_uri: String,
    pub session_id: String,
}

impl fmt::Debug for IdpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdpResponse")
            .field("provider_id", &self.provider_id)
            .finish_non_exhaustive()
    }
}

impl IdpResponse {
    pub fn body(&self, reauthenticate: bool) -> JsonValue {
        let mut body = json!({
            "requestUri": self.request_uri,
            "sessionId": self.session_id,
            "returnIdpCredential": true,
        });
        if reauthenticate {
            body["autoCreate"] = json!(false);
        }
        body
    }
}

pub fn callback_url(page: &str) -> Option<String> {
    let (scheme, rest) = page.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())?;
    Some(format!("{scheme}://{host}{CALLBACK_PATH}"))
}

pub async fn popup_response(
    auth: &Auth,
    provider: &FederatedAuthProvider,
) -> Result<IdpResponse, FirebaseError> {
    let continue_uri = app_url()
        .await
        .as_deref()
        .and_then(callback_url)
        .ok_or_else(|| {
            FirebaseError::new(
                MISSING_CONTINUE_URI,
                "the page has no address for the sign-in window to return to",
            )
        })?;
    let mut body = json!({ "providerId": provider.provider_id(), "continueUri": continue_uri });
    if !provider.scopes().is_empty() {
        body["oauthScope"] = json!(provider.scopes().join(","));
    }
    if !provider.custom_parameters().is_empty() {
        body["customParameter"] = json!(provider.custom_parameters());
    }
    let reply = auth.post("v1", "accounts:createAuthUri", body).await?;
    let (Some(url), Some(session_id)) = (text_of(&reply, "authUri"), text_of(&reply, "sessionId"))
    else {
        return Err(FirebaseError::new(
            INVALID_RESPONSE,
            "the reply has no usable authUri",
        ));
    };
    let args = AuthOpenSessionArgs {
        url,
        callback_scheme: continue_uri,
        ephemeral: None,
    };
    let returned = call::<AuthOpenSession>(&*default_host(), &args).await?;
    Ok(IdpResponse {
        provider_id: provider.provider_id().to_owned(),
        request_uri: returned.url,
        session_id,
    })
}

pub(crate) async fn provider_credential(
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    let app = get_app(DEFAULT_APP)?;
    let response = popup_response(&get_auth(&app), provider).await?;
    Ok(AuthCredential::Idp(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callback_is_on_the_page_origin() {
        assert_eq!(
            callback_url("https://app.example.test:8443/deep/path?q=1#top").as_deref(),
            Some("https://app.example.test:8443/__/nsh-firebase/callback")
        );
        assert_eq!(
            callback_url("http://127.0.0.1:8123").as_deref(),
            Some("http://127.0.0.1:8123/__/nsh-firebase/callback")
        );
        assert_eq!(callback_url("dev.nsh.firebase://open"), None);
        assert_eq!(callback_url("https:///nohost"), None);
        assert_eq!(callback_url("not a url"), None);
    }

    #[test]
    fn the_idp_response_posts_its_url_and_session() {
        let response = IdpResponse {
            provider_id: "google.com".to_owned(),
            request_uri: "https://app.example.test/__/nsh-firebase/callback?code=c".to_owned(),
            session_id: "session-1".to_owned(),
        };
        assert_eq!(
            response.body(false),
            json!({
                "requestUri": "https://app.example.test/__/nsh-firebase/callback?code=c",
                "sessionId": "session-1",
                "returnIdpCredential": true,
            })
        );
        assert_eq!(response.body(true)["autoCreate"], json!(false));
        assert!(!format!("{response:?}").contains("code=c"));
    }
}
