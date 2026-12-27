use nsh_firebase_core::FirebaseError;
use serde_json::{Map, Value as JsonValue, json};

use crate::{
    action::{ActionCodeInfo, ActionCodeSettings, ActionCodeUrl, settings_body},
    auth::{Auth, AuthUser, ToAuthCredential, UserCredential},
    constants::ActionCodeOperation,
    credentials::{AuthCredential, Credential},
    error::{
        INVALID_ARGUMENT, INVALID_RESPONSE, MISSING_RECAPTCHA_TOKEN, NO_CURRENT_USER,
        NO_SUCH_PROVIDER,
    },
    native,
    providers::{EmailAuthProvider, FederatedAuthProvider},
    web,
    wire::{list_of, merged, text_of},
};

pub async fn create_user_with_email_and_password(
    auth: &Auth,
    email: &str,
    password: &str,
) -> Result<UserCredential, FirebaseError> {
    auth.create_account(email, password).await
}

pub async fn sign_in_with_email_and_password(
    auth: &Auth,
    email: &str,
    password: &str,
) -> Result<UserCredential, FirebaseError> {
    let credential = EmailAuthProvider::credential(email, password);
    auth.sign_in(&AuthCredential::Email(credential)).await
}

pub async fn sign_in_anonymously(auth: &Auth) -> Result<UserCredential, FirebaseError> {
    auth.sign_in_anonymous().await
}

pub async fn sign_in_with_custom_token(
    auth: &Auth,
    token: &str,
) -> Result<UserCredential, FirebaseError> {
    sign_in_with_credential(auth, &Credential::CustomToken(token.to_owned())).await
}

pub async fn sign_in_with_credential(
    auth: &Auth,
    credential: &impl ToAuthCredential,
) -> Result<UserCredential, FirebaseError> {
    auth.sign_in(&credential.to_auth_credential()?).await
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileUpdate {
    pub display_name: Option<Option<String>>,
    pub photo_url: Option<Option<String>>,
}

impl Auth {
    pub async fn sign_in_with_email_link(
        &self,
        email: &str,
        email_link: &str,
    ) -> Result<UserCredential, FirebaseError> {
        let credential = EmailAuthProvider::credential_with_link(email, email_link)?;
        self.sign_in(&AuthCredential::Email(credential)).await
    }

    pub fn is_sign_in_with_email_link(&self, email_link: &str) -> bool {
        ActionCodeUrl::parse_link(email_link)
            .is_some_and(|url| url.operation == ActionCodeOperation::EmailSignin)
    }

    pub async fn sign_in_with_provider(
        &self,
        provider: &FederatedAuthProvider,
    ) -> Result<UserCredential, FirebaseError> {
        self.sign_in(&self.provider_credential(provider).await?)
            .await
    }

    pub async fn link_with_provider(
        &self,
        user: &AuthUser,
        provider: &FederatedAuthProvider,
    ) -> Result<UserCredential, FirebaseError> {
        let credential = self.provider_credential(provider).await?;
        self.link_with_credential(user, &credential).await
    }

    pub async fn reauthenticate_with_provider(
        &self,
        user: &AuthUser,
        provider: &FederatedAuthProvider,
    ) -> Result<UserCredential, FirebaseError> {
        let credential = self.provider_credential(provider).await?;
        self.reauthenticate_with_credential(user, &credential).await
    }

    pub async fn get_redirect_result(&self) -> Result<Option<UserCredential>, FirebaseError> {
        Ok(None)
    }

    pub async fn send_password_reset_email(
        &self,
        email: &str,
        settings: Option<&ActionCodeSettings>,
    ) -> Result<(), FirebaseError> {
        self.send_oob("PASSWORD_RESET", email, settings).await
    }

    pub async fn send_sign_in_link_to_email(
        &self,
        email: &str,
        settings: &ActionCodeSettings,
    ) -> Result<(), FirebaseError> {
        if !settings.handle_code_in_app {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "an email sign-in link needs handle_code_in_app",
            ));
        }
        self.send_oob("EMAIL_SIGNIN", email, Some(settings)).await
    }

    async fn send_oob(
        &self,
        request_type: &str,
        email: &str,
        settings: Option<&ActionCodeSettings>,
    ) -> Result<(), FirebaseError> {
        let body = merged(
            json!({ "requestType": request_type, "email": email }),
            settings_body(settings)?,
        );
        self.post("v1", "accounts:sendOobCode", body).await?;
        Ok(())
    }

    pub async fn confirm_password_reset(
        &self,
        oob_code: &str,
        new_password: &str,
    ) -> Result<(), FirebaseError> {
        let body = json!({ "oobCode": oob_code, "newPassword": new_password });
        self.post("v1", "accounts:resetPassword", body).await?;
        Ok(())
    }

    pub async fn check_action_code(&self, oob_code: &str) -> Result<ActionCodeInfo, FirebaseError> {
        let body = json!({ "oobCode": oob_code });
        ActionCodeInfo::of(&self.post("v1", "accounts:resetPassword", body).await?)
    }

    pub async fn verify_password_reset_code(
        &self,
        oob_code: &str,
    ) -> Result<String, FirebaseError> {
        self.check_action_code(oob_code)
            .await?
            .email
            .ok_or_else(|| FirebaseError::new(INVALID_RESPONSE, "the reply has no usable email"))
    }

    pub async fn apply_action_code(&self, oob_code: &str) -> Result<(), FirebaseError> {
        let body = json!({ "oobCode": oob_code });
        self.post("v1", "accounts:update", body).await?;
        Ok(())
    }

    pub async fn fetch_sign_in_methods_for_email(
        &self,
        email: &str,
    ) -> Result<Vec<String>, FirebaseError> {
        let body = json!({ "identifier": email, "continueUri": "http://localhost" });
        let reply = self.post("v1", "accounts:createAuthUri", body).await?;
        let methods = reply.get("signinMethods").and_then(JsonValue::as_array);
        Ok(methods
            .into_iter()
            .flatten()
            .filter_map(JsonValue::as_str)
            .map(str::to_owned)
            .collect())
    }

    pub async fn revoke_token(&self, authorization_code: &str) -> Result<(), FirebaseError> {
        self.revoke("CODE", authorization_code).await
    }

    pub async fn revoke_access_token(&self, access_token: &str) -> Result<(), FirebaseError> {
        self.revoke("ACCESS_TOKEN", access_token).await
    }

    async fn revoke(&self, token_type: &str, token: &str) -> Result<(), FirebaseError> {
        let user = self.user().get_untracked().ok_or_else(|| {
            FirebaseError::new(NO_CURRENT_USER, "no user is signed in; nothing to revoke")
        })?;
        let body = json!({ "providerId": "apple.com", "tokenType": token_type, "token": token });
        self.post_as(&user, "v2", "accounts:revokeToken", body)
            .await?;
        Ok(())
    }

    pub async fn initialize_recaptcha_config(&self) -> Result<(), FirebaseError> {
        let query = [
            ("clientType", "CLIENT_TYPE_WEB"),
            ("version", "RECAPTCHA_ENTERPRISE"),
        ];
        let reply = self.get("v2", "recaptchaConfig", &query).await?;
        let enforced = list_of(&reply, "recaptchaEnforcementState").any(|state| {
            text_of(state, "provider").is_some()
                && text_of(state, "enforcementState").as_deref() == Some("ENFORCE")
        });
        if enforced {
            return Err(FirebaseError::new(
                MISSING_RECAPTCHA_TOKEN,
                "the project enforces reCAPTCHA Enterprise, whose tokens this app cannot make",
            ));
        }
        Ok(())
    }

    pub async fn unlink(
        &self,
        user: &AuthUser,
        provider_id: &str,
    ) -> Result<AuthUser, FirebaseError> {
        if !user
            .provider_data
            .iter()
            .any(|info| info.provider_id == provider_id)
        {
            return Err(FirebaseError::new(
                NO_SUCH_PROVIDER,
                format!("the account does not have the provider {provider_id}"),
            ));
        }
        self.update_account(user, json!({ "deleteProvider": [provider_id] }))
            .await
    }

    pub async fn update_profile(
        &self,
        user: &AuthUser,
        update: &ProfileUpdate,
    ) -> Result<AuthUser, FirebaseError> {
        let mut changes = Map::new();
        let mut deleted = Vec::new();
        let fields = [
            (&update.display_name, "displayName", "DISPLAY_NAME"),
            (&update.photo_url, "photoUrl", "PHOTO_URL"),
        ];
        for (value, name, attribute) in fields {
            match value {
                Some(Some(value)) if !value.is_empty() => {
                    changes.insert(name.to_owned(), json!(value));
                }
                Some(_) => deleted.push(attribute),
                None => {}
            }
        }
        if !deleted.is_empty() {
            changes.insert("deleteAttribute".to_owned(), json!(deleted));
        }
        if changes.is_empty() {
            return Ok(user.clone());
        }
        self.update_account(user, JsonValue::Object(changes)).await
    }

    pub async fn update_display_name(
        &self,
        user: &AuthUser,
        display_name: Option<&str>,
    ) -> Result<AuthUser, FirebaseError> {
        let update = ProfileUpdate {
            display_name: Some(display_name.map(str::to_owned)),
            photo_url: None,
        };
        self.update_profile(user, &update).await
    }

    pub async fn update_photo_url(
        &self,
        user: &AuthUser,
        photo_url: Option<&str>,
    ) -> Result<AuthUser, FirebaseError> {
        let update = ProfileUpdate {
            display_name: None,
            photo_url: Some(photo_url.map(str::to_owned)),
        };
        self.update_profile(user, &update).await
    }

    pub async fn update_email(
        &self,
        user: &AuthUser,
        email: &str,
    ) -> Result<AuthUser, FirebaseError> {
        self.update_account(user, json!({ "email": email })).await
    }

    pub async fn update_password(
        &self,
        user: &AuthUser,
        password: &str,
    ) -> Result<AuthUser, FirebaseError> {
        self.update_account(user, json!({ "password": password }))
            .await
    }

    pub async fn send_email_verification(
        &self,
        user: &AuthUser,
        settings: Option<&ActionCodeSettings>,
    ) -> Result<(), FirebaseError> {
        let body = merged(
            json!({ "requestType": "VERIFY_EMAIL" }),
            settings_body(settings)?,
        );
        self.post_as(user, "v1", "accounts:sendOobCode", body)
            .await?;
        Ok(())
    }

    pub async fn verify_before_update_email(
        &self,
        user: &AuthUser,
        new_email: &str,
        settings: Option<&ActionCodeSettings>,
    ) -> Result<(), FirebaseError> {
        let body = merged(
            json!({ "requestType": "VERIFY_AND_CHANGE_EMAIL", "newEmail": new_email }),
            settings_body(settings)?,
        );
        self.post_as(user, "v1", "accounts:sendOobCode", body)
            .await?;
        Ok(())
    }
}

impl Auth {
    async fn provider_credential(
        &self,
        provider: &FederatedAuthProvider,
    ) -> Result<AuthCredential, FirebaseError> {
        if nsh_core::prelude::try_os() == Some(nsh_core::platform::Os::Web) {
            web::provider_credential(provider).await
        } else if native::signs_in_through_browser(provider).await {
            native::browser_credential(self, provider).await
        } else {
            native::provider_credential(provider).await
        }
    }
}
