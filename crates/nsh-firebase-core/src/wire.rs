use std::{future::Future, pin::pin, task::Poll, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value as JsonValue};

use crate::{
    error::{FirebaseError, HOST_ERROR, INVALID_ARGUMENT, TIMEOUT},
    host::FirebaseHost,
    wire_gen::{CoreCapabilitiesReply, FEATURES},
};

pub type Capabilities = CoreCapabilitiesReply;

pub trait WireCall {
    const NAME: &'static str;
    const TIMEOUT_MS: u64;
    type Args: Serialize;
    type Reply: DeserializeOwned;
}

impl Capabilities {
    pub fn lists(&self, name: &str) -> bool {
        if let Some((_, feature)) = FEATURES.iter().find(|(call, _)| *call == name) {
            return self.features.iter().any(|known| known == feature);
        }
        match name.split('.').nth(1) {
            Some("core") => !self.products.is_empty(),
            Some(product) => self.products.iter().any(|known| known == product),
            None => false,
        }
    }
}

pub async fn call<C: WireCall>(
    host: &dyn FirebaseHost,
    args: &C::Args,
) -> Result<C::Reply, FirebaseError> {
    call_within::<C>(host, args, Duration::from_millis(C::TIMEOUT_MS)).await
}

pub async fn call_within<C: WireCall>(
    host: &dyn FirebaseHost,
    args: &C::Args,
    timeout: Duration,
) -> Result<C::Reply, FirebaseError> {
    let args = serde_json::to_value(args).map_err(|_| {
        FirebaseError::new(
            INVALID_ARGUMENT,
            format!("the arguments of {} are not JSON", C::NAME),
        )
    })?;
    let reply = within(C::NAME, timeout, host.call(C::NAME, args)).await?;
    let reply = match reply {
        JsonValue::Null => JsonValue::Object(Map::new()),
        reply => reply,
    };
    serde_json::from_value(reply).map_err(|_| {
        FirebaseError::new(
            HOST_ERROR,
            format!("{} answered with another shape", C::NAME),
        )
    })
}

pub(crate) async fn within<T>(
    what: &str,
    timeout: Duration,
    work: impl Future<Output = Result<T, FirebaseError>>,
) -> Result<T, FirebaseError> {
    if timeout.is_zero() || nsh_core::prelude::try_os().is_none() {
        return work.await;
    }
    let mut work = pin!(work);
    let mut delay = pin!(nsh_core::prelude::timer(timeout));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(result) = work.as_mut().poll(cx) {
            return Poll::Ready(result);
        }
        delay.as_mut().poll(cx).map(|()| {
            Err(FirebaseError::new(
                TIMEOUT,
                format!("{what} timed out after {} ms", timeout.as_millis()),
            ))
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        host::HostCallFuture,
        wire_gen::{self as wire, Empty},
    };

    struct Answers(Result<JsonValue, FirebaseError>);

    impl FirebaseHost for Answers {
        fn call(&self, _name: &str, _args: JsonValue) -> HostCallFuture {
            Box::pin(std::future::ready(self.0.clone()))
        }

        fn post(&self, _name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_missing_reply_field_is_a_host_error_that_repeats_nothing() {
        let host = Answers(Ok(serde_json::json!({ "tokan": "fake-token" })));
        let error = call::<wire::MessagingToken>(&host, &wire::MessagingTokenArgs::default())
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, HOST_ERROR);
        assert!(!error.to_string().contains("fake-token"));
    }

    #[tokio::test]
    async fn an_empty_answer_fits_a_call_without_a_reply() {
        let host = Answers(Ok(JsonValue::Null));
        assert!(
            call::<wire::CrashlyticsCrash>(&host, &Empty::default())
                .await
                .is_ok()
        );
    }

    #[test]
    fn capabilities_list_products_and_features() {
        let capabilities = Capabilities {
            products: vec!["messaging".to_owned()],
            features: vec!["session".to_owned()],
            ..Capabilities::default()
        };
        assert!(capabilities.lists("firebase.messaging.token"));
        assert!(capabilities.lists("firebase.auth.openSession"));
        assert!(capabilities.lists("firebase.core.configure"));
        assert!(!capabilities.lists("firebase.auth.secureGet"));
        assert!(!capabilities.lists("firebase.crashlytics.log"));
    }
}
