use std::sync::Arc;

use nsh_firebase_core::{
    FirebaseError, FirebaseHost, call,
    wire_gen::{
        AnalyticsAppInstanceId, AnalyticsGetGoogleAnalyticsClientId,
        AnalyticsInitiateOnDeviceConversion, AnalyticsInitiateOnDeviceConversionArgs,
        AnalyticsLogEvent, AnalyticsLogEventArgs, AnalyticsLogScreenView,
        AnalyticsLogScreenViewArgs, AnalyticsLogTransaction, AnalyticsLogTransactionArgs,
        AnalyticsResetData, AnalyticsSessionId, AnalyticsSetCollectionEnabled,
        AnalyticsSetCollectionEnabledArgs, AnalyticsSetConsent, AnalyticsSetConsentArgs,
        AnalyticsSetDefaultEventParameters, AnalyticsSetDefaultEventParametersArgs,
        AnalyticsSetSessionTimeout, AnalyticsSetSessionTimeoutArgs, AnalyticsSetUserId,
        AnalyticsSetUserIdArgs, AnalyticsSetUserProperty, AnalyticsSetUserPropertyArgs, Empty,
    },
};
use serde_json::{Map, Value as JsonValue};

use crate::{
    model::{Consent, ConsentStatus},
    validate::{validate_event_name, validate_params, validate_user_property},
};

#[derive(Clone)]
pub struct NativeAnalytics {
    host: Arc<dyn FirebaseHost>,
}

impl NativeAnalytics {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self { host }
    }

    pub async fn log_event(
        &self,
        name: &str,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_event_name(name)?;
        self.log_reserved_event(name, params).await
    }

    pub(crate) async fn log_reserved_event(
        &self,
        name: &str,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_params(params.as_ref())?;
        let args = AnalyticsLogEventArgs {
            name: name.to_owned(),
            params: params.unwrap_or_else(|| JsonValue::Object(Map::new())),
        };
        call::<AnalyticsLogEvent>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn log_screen_view(
        &self,
        screen_name: &str,
        screen_class: Option<&str>,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_params(params.as_ref())?;
        let args = AnalyticsLogScreenViewArgs {
            screen_name: Some(screen_name.to_owned()),
            screen_class: screen_class.map(str::to_owned),
            params,
        };
        call::<AnalyticsLogScreenView>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn set_user_property(
        &self,
        key: &str,
        value: JsonValue,
    ) -> Result<(), FirebaseError> {
        validate_user_property(key, &value)?;
        let args = AnalyticsSetUserPropertyArgs {
            name: key.to_owned(),
            value: match value {
                JsonValue::Null => None,
                JsonValue::String(text) => Some(text),
                other => Some(other.to_string()),
            },
        };
        call::<AnalyticsSetUserProperty>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn set_user_id(&self, user_id: Option<&str>) -> Result<(), FirebaseError> {
        let args = AnalyticsSetUserIdArgs {
            user_id: user_id.map(str::to_owned),
        };
        call::<AnalyticsSetUserId>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn set_consent(&self, consent: &Consent) -> Result<(), FirebaseError> {
        let text = |status: ConsentStatus| status.as_str().to_owned();
        let args = AnalyticsSetConsentArgs {
            ad_storage: consent.ad_storage.map(text),
            analytics_storage: Some(text(consent.analytics_storage)),
            ad_user_data: consent.ad_user_data.map(text),
            ad_personalization: consent.ad_personalization.map(text),
        };
        call::<AnalyticsSetConsent>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn set_analytics_collection_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        let args = AnalyticsSetCollectionEnabledArgs { enabled };
        call::<AnalyticsSetCollectionEnabled>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn set_session_timeout_duration(&self, ms: u64) -> Result<(), FirebaseError> {
        let args = AnalyticsSetSessionTimeoutArgs {
            ms: i64::try_from(ms).unwrap_or(i64::MAX),
        };
        call::<AnalyticsSetSessionTimeout>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn reset_analytics_data(&self) -> Result<(), FirebaseError> {
        call::<AnalyticsResetData>(&*self.host, &Empty {})
            .await
            .map(drop)
    }

    pub async fn set_default_event_parameters(
        &self,
        params: Option<JsonValue>,
    ) -> Result<(), FirebaseError> {
        validate_params(params.as_ref())?;
        let args = AnalyticsSetDefaultEventParametersArgs { params };
        call::<AnalyticsSetDefaultEventParameters>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub async fn get_app_instance_id(&self) -> Result<Option<String>, FirebaseError> {
        let reply = call::<AnalyticsAppInstanceId>(&*self.host, &Empty {}).await?;
        Ok(reply.id)
    }

    pub async fn get_session_id(&self) -> Result<Option<i64>, FirebaseError> {
        let reply = call::<AnalyticsSessionId>(&*self.host, &Empty {}).await?;
        Ok(reply.id.and_then(|id| id.parse().ok()))
    }

    pub async fn get_google_analytics_client_id(&self) -> Result<String, FirebaseError> {
        let reply = call::<AnalyticsGetGoogleAnalyticsClientId>(&*self.host, &Empty {}).await?;
        Ok(reply.client_id)
    }

    pub async fn log_transaction(&self, transaction_id: &str) -> Result<(), FirebaseError> {
        let args = AnalyticsLogTransactionArgs {
            transaction_id: transaction_id.to_owned(),
        };
        call::<AnalyticsLogTransaction>(&*self.host, &args)
            .await
            .map(drop)
    }

    pub(crate) async fn initiate_on_device_conversion(
        &self,
        kind: &str,
        value: &str,
    ) -> Result<(), FirebaseError> {
        let args = AnalyticsInitiateOnDeviceConversionArgs {
            kind: kind.to_owned(),
            value: value.to_owned(),
        };
        call::<AnalyticsInitiateOnDeviceConversion>(&*self.host, &args)
            .await
            .map(drop)
    }
}
