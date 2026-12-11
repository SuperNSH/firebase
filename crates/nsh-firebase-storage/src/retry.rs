use std::{future::Future, time::Duration};

use nsh_core::{prelude::timer, time::unix_ms};
use nsh_firebase_core::{
    FirebaseError,
    error::{NETWORK, TIMEOUT},
    random_bytes,
};

use crate::wire::RETRY_LIMIT_EXCEEDED;

const FIRST_DELAY: Duration = Duration::from_secs(1);
const LONGEST_DELAY: Duration = Duration::from_secs(64);

pub(crate) enum Failure {
    Transient(FirebaseError),
    Fatal(FirebaseError),
}

impl From<FirebaseError> for Failure {
    fn from(error: FirebaseError) -> Self {
        if error.code == NETWORK || error.code == TIMEOUT {
            Self::Transient(error)
        } else {
            Self::Fatal(error)
        }
    }
}

pub(crate) fn is_retry_status(status: u16) -> bool {
    status == 408 || status == 429 || (500..600).contains(&status)
}

pub(crate) struct Backoff {
    failing_since: Option<f64>,
    delay: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            failing_since: None,
            delay: FIRST_DELAY,
        }
    }
}

impl Backoff {
    pub async fn after_failure(
        &mut self,
        error: FirebaseError,
        limit: Duration,
    ) -> Result<(), FirebaseError> {
        let now = unix_ms();
        let since = *self.failing_since.get_or_insert(now);
        let delay = self.delay + jitter();
        if now - since + delay.as_secs_f64() * 1000.0 > limit.as_secs_f64() * 1000.0 {
            return Err(FirebaseError {
                native_code: Some(error.code),
                ..FirebaseError::new(RETRY_LIMIT_EXCEEDED, "the time to retry ran out")
            });
        }
        self.delay = (self.delay * 2).min(LONGEST_DELAY);
        timer(delay).await;
        Ok(())
    }
}

fn jitter() -> Duration {
    let mut byte = [0];
    random_bytes(&mut byte);
    FIRST_DELAY.mul_f64(f64::from(byte[0]) / 256.0)
}

pub(crate) async fn with_retry<T, F>(
    limit: Duration,
    work: impl Fn() -> F,
) -> Result<T, FirebaseError>
where
    F: Future<Output = Result<T, Failure>>,
{
    let mut backoff = Backoff::default();
    loop {
        match work().await {
            Ok(value) => return Ok(value),
            Err(Failure::Fatal(error)) => return Err(error),
            Err(Failure::Transient(error)) => backoff.after_failure(error, limit).await?,
        }
    }
}
