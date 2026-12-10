use std::{future::Future, pin::Pin, rc::Rc, sync::Arc};

use serde_json::Value as JsonValue;

use crate::{error::FirebaseError, subscription::Subscription, wire::Capabilities};

pub type HostCallFuture = Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + Send>>;

pub type HostListener = Rc<dyn Fn(&JsonValue)>;

pub trait FirebaseHost: Send + Sync {
    fn available(&self) -> bool {
        true
    }
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture;
    fn post(&self, name: &str, args: JsonValue) -> Result<(), FirebaseError>;
    fn on(&self, _event: &str, _listener: HostListener) -> Subscription {
        Subscription::none()
    }
    fn capabilities(&self) -> Option<Capabilities> {
        None
    }
}

pub trait HostChannel: Send + Sync {
    fn call(
        &self,
        name: String,
        args: JsonValue,
    ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + Send>>;
    fn post(&self, name: String, args: JsonValue) -> Result<(), FirebaseError>;
}

pub struct NativeHost {
    channel: Arc<dyn HostChannel>,
}

impl NativeHost {
    pub fn new(channel: Arc<dyn HostChannel>) -> Self {
        Self { channel }
    }
}

impl FirebaseHost for NativeHost {
    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        self.channel.call(name.to_owned(), args)
    }

    fn post(&self, name: &str, args: JsonValue) -> Result<(), FirebaseError> {
        self.channel.post(name.to_owned(), args)
    }
}

pub struct PureHost;

impl FirebaseHost for PureHost {
    fn available(&self) -> bool {
        false
    }

    fn call(&self, name: &str, _args: JsonValue) -> HostCallFuture {
        let name = name.to_owned();
        Box::pin(async move {
            Err(FirebaseError::from_host_code(
                "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
                format!(
                    "no host answers `{name}` in the pure tier; use the product's fetch transport"
                ),
            ))
        })
    }

    fn post(&self, name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
        Err(FirebaseError::from_host_code(
            "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
            format!("no host answers `{name}` in the pure tier; use the product's fetch transport"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingChannel;

    impl HostChannel for FailingChannel {
        fn call(
            &self,
            name: String,
            _args: JsonValue,
        ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + Send>> {
            Box::pin(async move {
                Err(FirebaseError::from_host_code(
                    "ERR_ACCESS_DENIED",
                    format!("`{name}` is not granted"),
                ))
            })
        }

        fn post(&self, name: String, _args: JsonValue) -> Result<(), FirebaseError> {
            Err(FirebaseError::from_host_code(
                "ERR_ACCESS_DENIED",
                format!("`{name}` is not granted"),
            ))
        }
    }

    async fn call_code(host: &dyn FirebaseHost, name: &str) -> FirebaseError {
        host.call(name, JsonValue::Null).await.err().unwrap()
    }

    #[tokio::test]
    async fn a_refused_channel_maps_to_access_denied() {
        let host = NativeHost::new(Arc::new(FailingChannel));
        let error = call_code(&host, "firebase.auth.getUser").await;
        assert_eq!(error.code, crate::error::ACCESS_DENIED);
        assert_eq!(error.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
    }

    #[tokio::test]
    async fn the_pure_tier_fails_every_native_call() {
        let error = call_code(&PureHost, "firebase.core.ping").await;
        assert_eq!(error.code, crate::error::UNAVAILABLE);
    }

    #[test]
    fn a_refused_post_maps_to_access_denied() {
        let host = NativeHost::new(Arc::new(FailingChannel));
        let error = host
            .post("firebase.analytics.logEvent", JsonValue::Null)
            .unwrap_err();
        assert_eq!(error.code, crate::error::ACCESS_DENIED);
        assert_eq!(error.native_code.as_deref(), Some("ERR_ACCESS_DENIED"));
    }

    #[test]
    fn the_pure_tier_fails_every_native_post() {
        let error = PureHost
            .post("firebase.analytics.logEvent", JsonValue::Null)
            .unwrap_err();
        assert_eq!(error.code, crate::error::UNAVAILABLE);
    }
}
