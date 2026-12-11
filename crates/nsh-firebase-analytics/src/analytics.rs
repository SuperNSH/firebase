use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use nsh_firebase_core::{
    FirebaseApp, FirebaseError, default_host, error, is_native_supported, lock, wire::WireCall,
    wire_gen,
};
use serde_json::Value as JsonValue;

use crate::{
    client::Analytics, model::Consent, native::NativeAnalytics, validate::validate_user_property,
};

const LOG_EVENT: &str = wire_gen::AnalyticsLogEvent::NAME;

static CLIENTS: Mutex<BTreeMap<String, Analytics>> = Mutex::new(BTreeMap::new());

#[derive(Clone)]
pub struct FirebaseAnalytics {
    native: NativeAnalytics,
    pure: Option<Analytics>,
}

pub fn get_analytics(app: &Arc<FirebaseApp>) -> FirebaseAnalytics {
    let configured = lock(&CLIENTS).get(&app.name).cloned();
    FirebaseAnalytics::with(configured.filter(|client| Arc::ptr_eq(client.app(), app)))
}

pub fn initialize_analytics(client: Analytics) -> FirebaseAnalytics {
    lock(&CLIENTS).insert(client.app().name.clone(), client.clone());
    FirebaseAnalytics::with(Some(client))
}

pub async fn is_supported() -> bool {
    is_native_supported(LOG_EVENT).await
}

fn unavailable(what: &str) -> FirebaseError {
    FirebaseError::new(
        error::UNAVAILABLE,
        format!("{what} needs the Firebase SDK on iOS"),
    )
}

fn invalid(message: &str) -> FirebaseError {
    FirebaseError::new(error::INVALID_ARGUMENT, message)
}

fn is_e164(phone_number: &str) -> bool {
    let Some(digits) = phone_number.strip_prefix('+') else {
        return false;
    };
    (1..=15).contains(&digits.len())
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit())
}

impl FirebaseAnalytics {
    fn with(pure: Option<Analytics>) -> Self {
        Self {
            native: NativeAnalytics::new(default_host()),
            pure,
        }
    }

    async fn pure(&self) -> Option<&Analytics> {
        let client = self.pure.as_ref()?;
        if !client.prefers_native() {
            return Some(client);
        }
        let supported = is_native_supported(LOG_EVENT).await;
        let listed = default_host()
            .capabilities()
            .is_some_and(|capabilities| capabilities.lists(LOG_EVENT));
        (!(supported && listed)).then_some(client)
    }

    pub async fn log_event(
        &self,
        name: &str,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => client.log_event(name, params),
            None => self.native.log_event(name, params).await,
        }
    }

    pub async fn log_screen_view(
        &self,
        screen_name: &str,
        screen_class: Option<&str>,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => client.log_screen_view_with(screen_name, screen_class, params),
            None => {
                self.native
                    .log_screen_view(screen_name, screen_class, params)
                    .await
            }
        }
    }

    pub async fn set_user_property(
        &self,
        key: &str,
        value: JsonValue,
    ) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => client.set_user_property(key, value),
            None => self.native.set_user_property(key, value).await,
        }
    }

    pub async fn set_user_properties(
        &self,
        properties: &[(String, JsonValue)],
    ) -> Result<(), FirebaseError> {
        for (key, value) in properties {
            validate_user_property(key, value)?;
        }
        for (key, value) in properties {
            self.set_user_property(key, value.clone()).await?;
        }
        Ok(())
    }

    pub async fn set_user_id(&self, user_id: Option<&str>) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.set_user_id(user_id);
                Ok(())
            }
            None => self.native.set_user_id(user_id).await,
        }
    }

    pub async fn set_consent(&self, consent: Consent) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.set_consent(consent);
                Ok(())
            }
            None => self.native.set_consent(&consent).await,
        }
    }

    pub async fn set_analytics_collection_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.set_analytics_collection_enabled(enabled);
                Ok(())
            }
            None => self.native.set_analytics_collection_enabled(enabled).await,
        }
    }

    pub async fn set_session_timeout_duration(&self, ms: u64) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.set_session_timeout_duration(ms);
                Ok(())
            }
            None => self.native.set_session_timeout_duration(ms).await,
        }
    }

    pub async fn reset_analytics_data(&self) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.reset_analytics_data();
                Ok(())
            }
            None => self.native.reset_analytics_data().await,
        }
    }

    pub async fn set_default_event_parameters(
        &self,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => client.set_default_event_parameters(params),
            None => self.native.set_default_event_parameters(params).await,
        }
    }

    pub async fn get_app_instance_id(&self) -> Result<Option<String>, FirebaseError> {
        match self.pure().await {
            Some(client) => Ok(client.get_app_instance_id()),
            None => self.native.get_app_instance_id().await,
        }
    }

    pub async fn get_session_id(&self) -> Result<Option<i64>, FirebaseError> {
        match self.pure().await {
            Some(client) => Ok(client.get_session_id()),
            None => self.native.get_session_id().await,
        }
    }

    pub async fn get_google_analytics_client_id(&self) -> Result<String, FirebaseError> {
        match self.pure().await {
            Some(client) => Ok(client.client_id()),
            None => Err(FirebaseError::new(
                error::UNAVAILABLE,
                "only the Measurement Protocol client has a client id",
            )),
        }
    }

    pub async fn set_debug_view_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        match self.pure().await {
            Some(client) => {
                client.set_debug_view_enabled(enabled);
                Ok(())
            }
            None => Err(FirebaseError::new(
                error::UNAVAILABLE,
                "the Firebase SDK turns DebugView on from a launch argument",
            )),
        }
    }

    pub async fn log_transaction(&self, transaction_id: &str) -> Result<(), FirebaseError> {
        self.native.log_transaction(transaction_id).await
    }

    pub async fn initiate_on_device_conversion_measurement_with_email_address(
        &self,
        email_address: &str,
    ) -> Result<(), FirebaseError> {
        self.convert("email", email_address).await
    }

    pub async fn initiate_on_device_conversion_measurement_with_hashed_email_address(
        &self,
        hashed_email_address: &str,
    ) -> Result<(), FirebaseError> {
        self.convert("hashedEmail", hashed_email_address).await
    }

    pub async fn initiate_on_device_conversion_measurement_with_phone_number(
        &self,
        phone_number: &str,
    ) -> Result<(), FirebaseError> {
        if !is_e164(phone_number) {
            return Err(invalid("the phone number must be in E.164 format"));
        }
        self.convert("phone", phone_number).await
    }

    pub async fn initiate_on_device_conversion_measurement_with_hashed_phone_number(
        &self,
        hashed_phone_number: &str,
    ) -> Result<(), FirebaseError> {
        if is_e164(hashed_phone_number) {
            return Err(invalid("the phone number must be hashed"));
        }
        self.convert("hashedPhone", hashed_phone_number).await
    }

    async fn convert(&self, kind: &str, value: &str) -> Result<(), FirebaseError> {
        if value.is_empty() {
            return Err(invalid("on-device conversion needs a value"));
        }
        self.native.initiate_on_device_conversion(kind, value).await
    }

    pub(crate) async fn log_purchase_in_app(&self, params: JsonValue) -> Result<(), FirebaseError> {
        if !cfg!(target_os = "ios") {
            return Err(unavailable("in_app_purchase"));
        }
        self.native
            .log_reserved_event("in_app_purchase", Some(params))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_numbers_are_checked_as_e164() {
        assert!(is_e164("+14155550101"));
        for bad in [
            "14155550101",
            "+",
            "+0123",
            "+1415555x",
            "+1234567890123456",
        ] {
            assert!(!is_e164(bad), "{bad} must fail");
        }
    }
}
