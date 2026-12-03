use std::sync::Arc;

use serde_json::{Value as JsonValue, json};

use nsh_firebase_core::{
    error::{FirebaseError, HOST_ERROR, INVALID_ARGUMENT},
    host::FirebaseHost,
};

use crate::types::{RecordError, is_custom_value, unavailable_error, wire};

#[derive(Clone)]
pub struct Crashlytics {
    host: Arc<dyn FirebaseHost>,
}

impl Crashlytics {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self { host }
    }

    async fn call(&self, name: &str, args: JsonValue) -> Result<JsonValue, FirebaseError> {
        match self.host.call(name, args).await {
            Ok(value) => Ok(value),
            Err(error) if error.code == nsh_firebase_core::error::UNAVAILABLE => {
                Err(unavailable_error())
            }
            Err(error) => Err(error),
        }
    }

    pub async fn log(&self, message: &str) -> Result<(), FirebaseError> {
        self.call(wire::LOG, json!({ "message": message })).await?;
        Ok(())
    }

    pub async fn set_user_id(&self, id: &str) -> Result<(), FirebaseError> {
        self.call(wire::SET_USER_ID, json!({ "id": id })).await?;
        Ok(())
    }

    pub async fn set_attribute(&self, key: &str, value: JsonValue) -> Result<(), FirebaseError> {
        if !is_custom_value(&value) {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "crashlytics custom keys take a string, number or boolean",
            ));
        }
        self.call(wire::SET_CUSTOM_KEY, json!({ "key": key, "value": value }))
            .await?;
        Ok(())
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
        let mut args = json!({ "code": error.code, "message": &error.message });
        if let Some(stack) = &error.stack {
            args["stack"] = json!(stack);
        }
        self.call(wire::RECORD_ERROR, args).await?;
        Ok(())
    }

    pub async fn send_unsent_reports(&self) -> Result<(), FirebaseError> {
        self.call(wire::SEND_UNSENT_REPORTS, JsonValue::Null)
            .await?;
        Ok(())
    }

    pub async fn did_crash_on_previous_execution(&self) -> Result<bool, FirebaseError> {
        let reply = self.call(wire::DID_CRASH, JsonValue::Null).await?;
        reply
            .get("crashed")
            .and_then(JsonValue::as_bool)
            .ok_or_else(|| {
                FirebaseError::new(
                    HOST_ERROR,
                    format!("`{}` answered without a crashed flag", wire::DID_CRASH),
                )
            })
    }
}
