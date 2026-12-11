use std::{cell::RefCell, sync::Arc};

use nsh_firebase_core::{
    EmulatedService, EmulatorEndpoint, EmulatorOptions, FirebaseApp, FirebaseError,
    FirebaseService, LogLevel, RequestHeaderOptions, SDK_VERSION, logging::log,
    stream::StreamTransport,
};

use crate::wire::user_of;

const STREAM_SERVICE: &str = "google.firebase.dataconnect.v1.ConnectorStreamService.Connect";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorConfig {
    pub location: String,
    pub connector: String,
    pub service: String,
}

impl ConnectorConfig {
    pub fn new(location: &str, connector: &str, service: &str) -> Self {
        Self {
            location: location.to_owned(),
            connector: connector.to_owned(),
            service: service.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CallerSdkType {
    #[default]
    Core,
    Generated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmulatorSettings {
    pub is_secure: bool,
    pub automatic_host_mapping: bool,
}

impl Default for EmulatorSettings {
    fn default() -> Self {
        Self {
            is_secure: false,
            automatic_host_mapping: true,
        }
    }
}

pub(crate) struct Connector {
    pub app: Arc<FirebaseApp>,
    pub config: ConnectorConfig,
    pub sdk_type: CallerSdkType,
    pub transport: Arc<dyn StreamTransport>,
    emulator: RefCell<Option<String>>,
    user: RefCell<Option<String>>,
}

impl Connector {
    pub fn new(
        app: &Arc<FirebaseApp>,
        config: ConnectorConfig,
        sdk_type: CallerSdkType,
        transport: Arc<dyn StreamTransport>,
    ) -> Self {
        Self {
            app: Arc::clone(app),
            config,
            sdk_type,
            transport,
            emulator: RefCell::default(),
            user: RefCell::default(),
        }
    }

    pub fn use_emulator(&self, host: &str, port: u16, settings: EmulatorSettings) {
        let mut emulator = EmulatorOptions {
            keep_loopback: !settings.automatic_host_mapping
                || self.app.options.emulator.keep_loopback,
            ..EmulatorOptions::default()
        };
        let endpoint = EmulatorEndpoint {
            host: Some(host.to_owned()),
            port,
        };
        emulator.connect(EmulatedService::DataConnect, endpoint);
        let url = emulator.url(EmulatedService::DataConnect).map(|url| {
            if settings.is_secure {
                url.replacen("http", "https", 1)
            } else {
                url
            }
        });
        self.emulator.replace(url);
    }

    pub fn base_url(&self) -> String {
        self.emulator
            .borrow()
            .clone()
            .unwrap_or_else(|| self.app.service_url(FirebaseService::DataConnect, ""))
    }

    pub fn path(&self) -> String {
        format!(
            "{}/connectors/{}",
            self.service_path(),
            self.config.connector
        )
    }

    pub fn stream_url(&self) -> String {
        let project = &self.app.options.project_id;
        let ConnectorConfig {
            location, service, ..
        } = &self.config;
        let base = self.base_url().replacen("http", "ws", 1);
        format!("{base}/ws/{STREAM_SERVICE}/{project}/locations/{location}/services/{service}")
    }

    pub fn scope(&self) -> String {
        let ConnectorConfig {
            location,
            connector,
            service,
        } = &self.config;
        let project = &self.app.options.project_id;
        let app = &self.app.name;
        format!("{project}/{app}/{location}/{service}/{connector}")
    }

    pub fn user(&self) -> Option<String> {
        self.user.borrow().clone()
    }

    pub fn set_user_of(&self, token: Option<&str>) {
        self.user.replace(token.map(user_of));
    }

    pub async fn token(&self) -> Result<Option<String>, FirebaseError> {
        match self.app.auth_token(false).await {
            Ok(token) => {
                self.set_user_of(token.as_deref());
                Ok(token)
            }
            Err(error) if self.app.is_deleted() => Err(error),
            Err(error) => {
                let message = format!("no ID token: {}", error.code);
                log(LogLevel::Warn, "data-connect", &message);
                Ok(None)
            }
        }
    }

    pub async fn has_new_token(&self, used: Option<&str>) -> bool {
        match self.app.auth_token(true).await {
            Ok(Some(fresh)) => used != Some(fresh.as_str()),
            _ => false,
        }
    }

    pub async fn headers(&self) -> Result<Vec<(String, String)>, FirebaseError> {
        let token = self.token().await?;
        let mut headers = self
            .app
            .request_headers(RequestHeaderOptions::default())
            .await?;
        if self.sdk_type == CallerSdkType::Generated {
            for (_, value) in headers
                .iter_mut()
                .filter(|(name, _)| name == "X-Goog-Api-Client")
            {
                value.push_str(" nsh/gen");
            }
        }
        if let Some(token) = token {
            headers.push(("X-Firebase-Auth-Token".to_owned(), token));
        }
        for (name, value) in [
            ("X-Firebase-GMPID", self.app.options.app_id.clone()),
            ("X-Firebase-Client", format!("nsh-fire-dc/{SDK_VERSION}")),
            ("X-Client-Version", format!("nsh/{SDK_VERSION}")),
        ] {
            headers.push((name.to_owned(), value));
        }
        Ok(headers)
    }

    fn service_path(&self) -> String {
        let project = &self.app.options.project_id;
        let ConnectorConfig {
            location, service, ..
        } = &self.config;
        format!("projects/{project}/locations/{location}/services/{service}")
    }
}
