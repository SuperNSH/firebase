use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use nsh_core::{element::HttpResponse, platform::HttpRequest};
use nsh_firebase_core::{
    AuthScheme, FirebaseApp, FirebaseError, RequestHeaderOptions, send_within,
};

use crate::{
    retry::{Failure, is_retry_status, with_retry},
    wire::map_status_error,
};

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);
const OPERATION_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Upload,
    Download,
    Operation,
}

pub(crate) struct StorageRequest<'a> {
    pub kind: Kind,
    pub http: HttpRequest,
    pub path: &'a str,
    pub accept_status: Option<u16>,
}

struct RetryTimes {
    upload: AtomicU64,
    download: AtomicU64,
    operation: AtomicU64,
}

impl Default for RetryTimes {
    fn default() -> Self {
        Self {
            upload: AtomicU64::new(600_000),
            download: AtomicU64::new(600_000),
            operation: AtomicU64::new(120_000),
        }
    }
}

type TokenProvider = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct StorageTransport {
    app: Arc<FirebaseApp>,
    retry_times: Arc<RetryTimes>,
    auth: Option<TokenProvider>,
}

impl StorageTransport {
    pub fn new(app: &Arc<FirebaseApp>) -> Self {
        Self {
            app: Arc::clone(app),
            retry_times: Arc::default(),
            auth: None,
        }
    }

    pub fn set_auth(&mut self, auth: TokenProvider) {
        self.auth = Some(auth);
    }

    fn retry_cell(&self, kind: Kind) -> &AtomicU64 {
        match kind {
            Kind::Upload => &self.retry_times.upload,
            Kind::Download => &self.retry_times.download,
            Kind::Operation => &self.retry_times.operation,
        }
    }

    pub fn retry_time(&self, kind: Kind) -> Duration {
        Duration::from_millis(self.retry_cell(kind).load(Ordering::Relaxed))
    }

    pub fn set_retry_time(&self, kind: Kind, time: Duration) {
        let milliseconds = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        self.retry_cell(kind).store(milliseconds, Ordering::Relaxed);
    }

    pub async fn request(
        &self,
        request: &StorageRequest<'_>,
    ) -> Result<HttpResponse, FirebaseError> {
        with_retry(self.retry_time(request.kind), || self.attempt(request)).await
    }

    pub async fn attempt(&self, request: &StorageRequest<'_>) -> Result<HttpResponse, Failure> {
        let mut http = request.http.clone();
        for (name, value) in self.headers().await? {
            http = http.header(name, value);
        }
        let timeout = match request.kind {
            Kind::Operation => OPERATION_TIMEOUT,
            Kind::Upload | Kind::Download => TRANSFER_TIMEOUT,
        };
        let response = send_within(http, timeout).await?;
        let status = response.status();
        if response.ok() || request.accept_status == Some(status) {
            return Ok(response);
        }
        let error = map_status_error(status, request.path, &response.text());
        Err(if is_retry_status(status) {
            Failure::Transient(error)
        } else {
            Failure::Fatal(error)
        })
    }

    async fn headers(&self) -> Result<Vec<(String, String)>, FirebaseError> {
        let auth = self.auth.is_none().then_some(AuthScheme::Firebase);
        let mut headers = self
            .app
            .request_headers(RequestHeaderOptions {
                auth,
                ..RequestHeaderOptions::default()
            })
            .await?;
        headers.push((
            "X-Firebase-GMPID".to_owned(),
            self.app.options.app_id.clone(),
        ));
        headers.extend(auth_header(self.auth.as_deref()));
        Ok(headers)
    }
}

pub(crate) fn auth_header(
    auth: Option<&(dyn Fn() -> Option<String> + Send + Sync)>,
) -> Option<(String, String)> {
    let token = auth?()?;
    (!token.is_empty()).then(|| ("Authorization".to_owned(), format!("Firebase {token}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_auth_header_is_firebase_prefixed_and_optional() {
        let provider = || Some("id-token".to_owned());
        assert_eq!(
            auth_header(Some(&provider)),
            Some(("Authorization".to_owned(), "Firebase id-token".to_owned()))
        );
        let empty = || None::<String>;
        assert_eq!(auth_header(Some(&empty)), None);
        assert_eq!(auth_header(None), None);
    }
}
