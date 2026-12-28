use std::{sync::Arc, time::Duration};

use futures_util::future::LocalBoxFuture;
use nsh_core::platform::HttpRequest;
use nsh_firebase_core::{
    AuthScheme, EmulatedService, EmulatorEndpoint, EmulatorOptions, FirebaseApp, FirebaseOptions,
    FirebaseService, RequestHeaderOptions,
    stream::{PlatformTransport, StreamRequest, StreamTransport},
};
use serde_json::Value as JsonValue;

use crate::{
    stream::{CallableStream, within},
    wire::{
        self, DEFAULT_TIMEOUT, EMULATOR_PORT, FunctionsConfig, FunctionsError, callable_url,
        keeps_tokens_private, request_body,
    },
};

pub type TokenProvider = dyn Fn() -> Option<String> + Send + Sync;

type MessagingTokenProvider = dyn Fn() -> LocalBoxFuture<'static, Option<String>> + Send + Sync;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpsCallableOptions {
    pub timeout: Duration,
    pub limited_use_app_check_tokens: bool,
}

impl Default for HttpsCallableOptions {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            limited_use_app_check_tokens: false,
        }
    }
}

#[derive(Clone)]
enum Target {
    Name(String),
    Url(String),
}

#[derive(Clone)]
pub struct HttpsCallable {
    functions: Functions,
    target: Target,
    options: HttpsCallableOptions,
}

impl HttpsCallable {
    pub fn name(&self) -> &str {
        match &self.target {
            Target::Name(text) | Target::Url(text) => text,
        }
    }

    pub fn with_options(mut self, options: HttpsCallableOptions) -> Self {
        self.options = options;
        self
    }

    pub async fn call(&self, data: JsonValue) -> Result<JsonValue, FunctionsError> {
        self.functions
            .call_url(&self.url(), data, self.options)
            .await
    }

    pub async fn stream(&self, data: JsonValue) -> Result<CallableStream, FunctionsError> {
        self.functions
            .stream_url(&self.url(), data, self.options)
            .await
    }

    fn url(&self) -> String {
        match &self.target {
            Target::Name(name) => self.functions.callable_url(name),
            Target::Url(url) => url.clone(),
        }
    }
}

#[derive(Clone)]
pub struct Functions {
    app: Arc<FirebaseApp>,
    config: FunctionsConfig,
    auth: Option<Arc<TokenProvider>>,
    messaging_token: Option<Arc<MessagingTokenProvider>>,
    transport: Arc<dyn StreamTransport>,
    insecure_tokens: bool,
}

pub fn get_functions(app: &Arc<FirebaseApp>, region_or_custom_domain: Option<&str>) -> Functions {
    Functions::with_config(
        app,
        FunctionsConfig::region_or_custom_domain(region_or_custom_domain.unwrap_or_default()),
    )
}

impl Functions {
    pub fn new(app: &Arc<FirebaseApp>) -> Self {
        Self::with_config(app, FunctionsConfig::default())
    }

    pub fn with_config(app: &Arc<FirebaseApp>, config: FunctionsConfig) -> Self {
        Self {
            app: Arc::clone(app),
            config,
            auth: None,
            messaging_token: None,
            transport: Arc::new(PlatformTransport),
            insecure_tokens: false,
        }
    }

    pub fn with_auth(mut self, auth: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        self.auth = Some(Arc::new(auth));
        self
    }

    pub fn with_messaging_token(
        mut self,
        provider: impl Fn() -> LocalBoxFuture<'static, Option<String>> + Send + Sync + 'static,
    ) -> Self {
        self.messaging_token = Some(Arc::new(provider));
        self
    }

    pub fn with_stream_transport(mut self, transport: Arc<dyn StreamTransport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn allow_insecure_token_attachment(mut self, allowed: bool) -> Self {
        self.insecure_tokens = allowed;
        self
    }

    pub fn region(&self) -> &str {
        &self.config.region
    }

    pub fn custom_domain(&self) -> Option<&str> {
        self.config.custom_domain.as_deref()
    }

    pub fn connect_emulator(&mut self, host: Option<&str>, port: u16) {
        let mut emulator = EmulatorOptions {
            keep_loopback: self.app.options.emulator.keep_loopback,
            ..EmulatorOptions::default()
        };
        emulator.connect(
            EmulatedService::Functions,
            EmulatorEndpoint {
                host: host.map(str::to_owned),
                port,
            },
        );
        self.config.emulator = emulator.functions;
    }

    pub fn callable_url(&self, name: &str) -> String {
        let project_id = &self.app.options.project_id;
        let production = FirebaseOptions {
            emulator: EmulatorOptions::default(),
            ..self.app.options.clone()
        }
        .service_url(FirebaseService::Functions, &self.config.region);
        let base = self
            .app
            .service_url(FirebaseService::Functions, &self.config.region);
        if self.config.emulator.is_none() && base != production {
            return format!("{base}/{name}");
        }
        let emulator = self.config.emulator.clone().or_else(|| {
            project_id
                .starts_with("demo-")
                .then(|| EmulatorEndpoint::new(EMULATOR_PORT))
        });
        let config = FunctionsConfig {
            emulator,
            ..self.config.clone()
        };
        callable_url(&config, project_id, name)
    }

    pub fn https_callable(&self, name: impl Into<String>) -> HttpsCallable {
        self.callable(Target::Name(name.into()))
    }

    pub fn https_callable_from_url(&self, url: impl Into<String>) -> HttpsCallable {
        self.callable(Target::Url(url.into()))
    }

    pub async fn call(&self, name: &str, data: JsonValue) -> Result<JsonValue, FunctionsError> {
        self.https_callable(name).call(data).await
    }

    pub async fn stream(
        &self,
        name: &str,
        data: JsonValue,
    ) -> Result<CallableStream, FunctionsError> {
        self.https_callable(name).stream(data).await
    }

    fn callable(&self, target: Target) -> HttpsCallable {
        HttpsCallable {
            functions: self.clone(),
            target,
            options: HttpsCallableOptions::default(),
        }
    }

    async fn call_url(
        &self,
        url: &str,
        data: JsonValue,
        options: HttpsCallableOptions,
    ) -> Result<JsonValue, FunctionsError> {
        within(options.timeout, async {
            let mut request = HttpRequest::post(url, request_body(&data).into_bytes());
            for (name, value) in self.headers(url, options).await? {
                request = request.header(name, value);
            }
            let response = nsh_firebase_core::send(request).await?;
            wire::result_from_response(response.status(), &response.text())
        })
        .await
    }

    async fn stream_url(
        &self,
        url: &str,
        data: JsonValue,
        options: HttpsCallableOptions,
    ) -> Result<CallableStream, FunctionsError> {
        let mut request = StreamRequest::new("POST", url)
            .idle_timeout(options.timeout)
            .header("Accept", "text/event-stream")
            .body(request_body(&data));
        for (name, value) in within(options.timeout, self.headers(url, options)).await? {
            request = request.header(&name, &value);
        }
        Ok(CallableStream::new(
            self.transport.http(request),
            options.timeout,
        ))
    }

    async fn headers(
        &self,
        url: &str,
        options: HttpsCallableOptions,
    ) -> Result<Vec<(String, String)>, FunctionsError> {
        let content_type = ("Content-Type".to_owned(), "application/json".to_owned());
        if !self.insecure_tokens && !keeps_tokens_private(url) {
            return Ok(vec![content_type]);
        }
        let mut headers = self
            .app
            .request_headers(RequestHeaderOptions {
                auth: self.auth.is_none().then_some(AuthScheme::Bearer),
                limited_use_app_check: options.limited_use_app_check_tokens,
                ..RequestHeaderOptions::default()
            })
            .await?;
        if let Some(token) = self.auth.as_deref().and_then(|auth| auth()) {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
        }
        if let Some(provider) = &self.messaging_token
            && let Some(token) = provider().await
        {
            headers.push(("Firebase-Instance-ID-Token".to_owned(), token));
        }
        headers.push(content_type);
        Ok(headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(project_id: &str, name: &str) -> Arc<FirebaseApp> {
        let options = FirebaseOptions {
            project_id: project_id.to_owned(),
            ..FirebaseOptions::demo()
        };
        nsh_firebase_core::initialize_app(options, name).unwrap()
    }

    #[test]
    fn a_demo_project_calls_the_sandbox_emulator() {
        let functions = Functions::new(&app("demo-nsh", "functions-demo"));
        assert_eq!(
            functions.callable_url("ping"),
            "http://127.0.0.1:15001/demo-nsh/us-central1/ping"
        );
    }

    #[test]
    fn any_other_project_calls_production() {
        let app = app("my-proj", "functions-production");
        assert_eq!(
            Functions::new(&app).callable_url("ping"),
            "https://us-central1-my-proj.cloudfunctions.net/ping"
        );
        assert_eq!(
            get_functions(&app, Some("europe-west1")).callable_url("ping"),
            "https://europe-west1-my-proj.cloudfunctions.net/ping"
        );
        assert_eq!(
            get_functions(&app, Some("https://api.example.com/v1/")).callable_url("ping"),
            "https://api.example.com/v1/ping"
        );
    }

    #[test]
    fn an_emulator_wins_over_region_and_domain() {
        let app = app("my-proj", "functions-emulator");
        let mut functions = get_functions(&app, Some("https://api.example.com"));
        functions.connect_emulator(Some("10.0.0.9"), 5001);
        assert_eq!(
            functions.callable_url("add"),
            "http://10.0.0.9:5001/my-proj/us-central1/add"
        );
        app.connect_emulator(EmulatedService::Functions, EmulatorEndpoint::new(5002));
        assert_eq!(
            get_functions(&app, Some("europe-west1")).callable_url("add"),
            "http://127.0.0.1:5002/my-proj/europe-west1/add"
        );
    }

    #[test]
    fn a_callable_keeps_its_name_or_url() {
        let functions = Functions::new(&app("demo-nsh", "functions-names"));
        assert_eq!(functions.https_callable("ping").name(), "ping");
        let from_url = functions.https_callable_from_url("https://fn.example.com/x");
        assert_eq!(from_url.name(), "https://fn.example.com/x");
        assert_eq!(from_url.url(), "https://fn.example.com/x");
    }
}
