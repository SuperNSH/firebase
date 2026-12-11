use std::{fmt::Display, future::Future, sync::Arc};

use nsh_firebase_core::{
    call, default_host,
    error::{FirebaseError, INVALID_ARGUMENT},
    host::FirebaseHost,
    is_native_supported,
    wire::WireCall,
    wire_gen::{
        CrashlyticsCheckForUnsentReports, CrashlyticsCrash, CrashlyticsDeleteUnsentReports,
        CrashlyticsDidCrashDuringPreviousExecution, CrashlyticsIsCollectionEnabled, CrashlyticsLog,
        CrashlyticsLogArgs, CrashlyticsRecordError, CrashlyticsSendUnsentReports,
        CrashlyticsSetCollectionEnabled, CrashlyticsSetCollectionEnabledArgs,
        CrashlyticsSetCustomKey, CrashlyticsSetCustomKeyArgs, CrashlyticsSetUserId,
        CrashlyticsSetUserIdArgs, Empty,
    },
};
use serde_json::Value as JsonValue;

use crate::types::{RecordError, is_custom_value, named};

#[derive(Clone)]
pub struct Crashlytics {
    host: Arc<dyn FirebaseHost>,
}

pub fn get_crashlytics() -> Crashlytics {
    Crashlytics::new(default_host())
}

pub async fn is_supported() -> bool {
    is_native_supported(CrashlyticsLog::NAME).await
}

impl Crashlytics {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self { host }
    }

    async fn call<C: WireCall>(&self, args: &C::Args) -> Result<C::Reply, FirebaseError> {
        call::<C>(&*self.host, args).await.map_err(named)
    }

    pub async fn log(&self, message: &str) -> Result<(), FirebaseError> {
        let args = CrashlyticsLogArgs {
            message: message.to_owned(),
        };
        self.call::<CrashlyticsLog>(&args).await.map(drop)
    }

    pub async fn set_user_id(&self, id: &str) -> Result<(), FirebaseError> {
        let args = CrashlyticsSetUserIdArgs { id: id.to_owned() };
        self.call::<CrashlyticsSetUserId>(&args).await.map(drop)
    }

    pub async fn set_attribute(&self, key: &str, value: JsonValue) -> Result<(), FirebaseError> {
        if !is_custom_value(&value) {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "crashlytics custom keys take a string, number or boolean",
            ));
        }
        let args = CrashlyticsSetCustomKeyArgs {
            key: key.to_owned(),
            value,
        };
        self.call::<CrashlyticsSetCustomKey>(&args).await.map(drop)
    }

    pub async fn set_attributes(
        &self,
        attributes: &[(String, JsonValue)],
    ) -> Result<(), FirebaseError> {
        for (key, value) in attributes {
            self.set_attribute(key, value.clone()).await?;
        }
        Ok(())
    }

    pub async fn record_error(&self, error: &RecordError) -> Result<(), FirebaseError> {
        self.call::<CrashlyticsRecordError>(&error.args())
            .await
            .map(drop)
    }

    pub async fn capture_errors<T, E: Display>(
        &self,
        work: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let result = work.await;
        if let Err(error) = &result {
            let _ = self
                .record_error(&RecordError::message(error.to_string()))
                .await;
        }
        result
    }

    pub async fn crash(&self) -> Result<(), FirebaseError> {
        self.call::<CrashlyticsCrash>(&Empty {}).await.map(drop)
    }

    pub async fn set_crashlytics_collection_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        self.call::<CrashlyticsSetCollectionEnabled>(&CrashlyticsSetCollectionEnabledArgs {
            enabled,
        })
        .await
        .map(drop)
    }

    pub async fn is_crashlytics_collection_enabled(&self) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<CrashlyticsIsCollectionEnabled>(&Empty {})
            .await?;
        Ok(reply.enabled)
    }

    pub async fn check_for_unsent_reports(&self) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<CrashlyticsCheckForUnsentReports>(&Empty {})
            .await?;
        Ok(reply.unsent)
    }

    pub async fn delete_unsent_reports(&self) -> Result<(), FirebaseError> {
        self.call::<CrashlyticsDeleteUnsentReports>(&Empty {})
            .await
            .map(drop)
    }

    pub async fn send_unsent_reports(&self) -> Result<(), FirebaseError> {
        self.call::<CrashlyticsSendUnsentReports>(&Empty {})
            .await
            .map(drop)
    }

    pub async fn did_crash_on_previous_execution(&self) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<CrashlyticsDidCrashDuringPreviousExecution>(&Empty {})
            .await?;
        Ok(reply.crashed)
    }
}
