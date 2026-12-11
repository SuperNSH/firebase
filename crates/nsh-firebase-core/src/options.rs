use serde_json::Value as JsonValue;

use crate::error::FirebaseError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmulatorEndpoint {
    pub host: Option<String>,
    pub port: u16,
}

impl EmulatorEndpoint {
    pub fn new(port: u16) -> Self {
        Self { host: None, port }
    }

    pub fn base_url(&self) -> String {
        format!(
            "http://{}:{}",
            self.host.as_deref().unwrap_or("127.0.0.1"),
            self.port
        )
    }
}

const ANDROID_EMULATOR_HOST: &str = "10.0.2.2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmulatedService {
    Auth,
    Database,
    Storage,
    Firestore,
    Functions,
    DataConnect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirebaseService {
    IdentityToolkit,
    SecureToken,
    Database,
    Firestore,
    Functions,
    Storage,
    DataConnect,
    Installations,
    RemoteConfig,
    RemoteConfigRealtime,
    AppCheck,
    Ai,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmulatorOptions {
    pub auth: Option<EmulatorEndpoint>,
    pub database: Option<EmulatorEndpoint>,
    pub storage: Option<EmulatorEndpoint>,
    pub firestore: Option<EmulatorEndpoint>,
    pub functions: Option<EmulatorEndpoint>,
    pub data_connect: Option<EmulatorEndpoint>,
    pub keep_loopback: bool,
}

impl EmulatorOptions {
    pub fn connect(&mut self, service: EmulatedService, endpoint: EmulatorEndpoint) {
        self.connect_on(service, endpoint, cfg!(target_os = "android"));
    }

    fn connect_on(
        &mut self,
        service: EmulatedService,
        mut endpoint: EmulatorEndpoint,
        android: bool,
    ) {
        let loopback = matches!(
            endpoint.host.as_deref(),
            None | Some("127.0.0.1" | "localhost")
        );
        if android && !loopback && !self.keep_loopback {
            endpoint.host = Some(ANDROID_EMULATOR_HOST.to_owned());
        }
        *self.slot(service) = Some(endpoint);
    }

    pub fn url(&self, service: EmulatedService) -> Option<String> {
        match service {
            EmulatedService::Auth => &self.auth,
            EmulatedService::Database => &self.database,
            EmulatedService::Storage => &self.storage,
            EmulatedService::Firestore => &self.firestore,
            EmulatedService::Functions => &self.functions,
            EmulatedService::DataConnect => &self.data_connect,
        }
        .as_ref()
        .map(EmulatorEndpoint::base_url)
    }

    fn slot(&mut self, service: EmulatedService) -> &mut Option<EmulatorEndpoint> {
        match service {
            EmulatedService::Auth => &mut self.auth,
            EmulatedService::Database => &mut self.database,
            EmulatedService::Storage => &mut self.storage,
            EmulatedService::Firestore => &mut self.firestore,
            EmulatedService::Functions => &mut self.functions,
            EmulatedService::DataConnect => &mut self.data_connect,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct FirebaseOptions {
    pub api_key: String,
    pub app_id: String,
    pub project_id: String,
    pub database_url: Option<String>,
    pub auth_url: Option<String>,
    pub storage_bucket: Option<String>,
    pub auth_domain: Option<String>,
    pub messaging_sender_id: Option<String>,
    pub measurement_id: Option<String>,
    pub ios_client_id: Option<String>,
    pub android_client_id: Option<String>,
    pub ios_bundle_id: Option<String>,
    pub app_group_id: Option<String>,
    pub deep_link_url_scheme: Option<String>,
    pub tracking_id: Option<String>,
    pub recaptcha_site_key: Option<String>,
    pub emulator: EmulatorOptions,
}

impl std::fmt::Debug for FirebaseOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirebaseOptions")
            .field("api_key", &"[redacted]")
            .field("app_id", &self.app_id)
            .field("project_id", &self.project_id)
            .field("database_url", &self.database_url)
            .field("auth_url", &self.auth_url)
            .field("storage_bucket", &self.storage_bucket)
            .field("emulator", &self.emulator)
            .finish_non_exhaustive()
    }
}

impl FirebaseOptions {
    pub fn demo() -> Self {
        Self {
            api_key: "demo-nsh-fake-api-key".to_owned(),
            app_id: "1:000000000000:web:demo-nsh".to_owned(),
            project_id: "demo-nsh".to_owned(),
            database_url: Some("http://127.0.0.1:19000".to_owned()),
            auth_url: Some("http://127.0.0.1:19099".to_owned()),
            storage_bucket: Some("demo-nsh.firebasestorage.app".to_owned()),
            emulator: EmulatorOptions {
                auth: Some(EmulatorEndpoint::new(19_099)),
                database: Some(EmulatorEndpoint::new(19_000)),
                storage: Some(EmulatorEndpoint::new(19_199)),
                ..EmulatorOptions::default()
            },
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<(), FirebaseError> {
        if self.project_id.is_empty() {
            Err(FirebaseError::new(
                crate::error::INVALID_ARGUMENT,
                "FirebaseOptions.project_id is empty",
            ))
        } else {
            Ok(())
        }
    }

    pub fn auth_base_url(&self) -> Option<String> {
        self.emulator
            .url(EmulatedService::Auth)
            .or_else(|| self.auth_url.clone())
    }

    pub fn database_base_url(&self) -> Option<String> {
        self.emulator
            .url(EmulatedService::Database)
            .or_else(|| self.database_url.clone())
            .or_else(|| {
                Some(format!(
                    "https://{}-default-rtdb.firebaseio.com",
                    self.project_id
                ))
            })
    }

    pub fn storage_base_url(&self) -> Option<String> {
        self.emulator.url(EmulatedService::Storage).or_else(|| {
            self.storage_bucket
                .as_ref()
                .map(|bucket| format!("https://firebasestorage.googleapis.com/v0/b/{bucket}/o"))
        })
    }

    pub fn service_url(&self, service: FirebaseService, region: &str) -> String {
        let emulated = |emulated: EmulatedService, production: &str| {
            self.emulator
                .url(emulated)
                .unwrap_or_else(|| production.to_owned())
        };
        match service {
            FirebaseService::IdentityToolkit => {
                self.auth_service_url("identitytoolkit.googleapis.com")
            }
            FirebaseService::SecureToken => self.auth_service_url("securetoken.googleapis.com"),
            FirebaseService::Database => self.database_base_url().unwrap_or_default(),
            FirebaseService::Firestore => emulated(
                EmulatedService::Firestore,
                "https://firestore.googleapis.com",
            ),
            FirebaseService::Storage => emulated(
                EmulatedService::Storage,
                "https://firebasestorage.googleapis.com",
            ),
            FirebaseService::DataConnect => emulated(
                EmulatedService::DataConnect,
                "https://firebasedataconnect.googleapis.com",
            ),
            FirebaseService::Functions => match self.emulator.url(EmulatedService::Functions) {
                Some(base) => format!("{base}/{}/{region}", self.project_id),
                None => format!("https://{region}-{}.cloudfunctions.net", self.project_id),
            },
            FirebaseService::Installations => {
                "https://firebaseinstallations.googleapis.com".to_owned()
            }
            FirebaseService::RemoteConfig => {
                "https://firebaseremoteconfig.googleapis.com".to_owned()
            }
            FirebaseService::RemoteConfigRealtime => {
                "https://firebaseremoteconfigrealtime.googleapis.com".to_owned()
            }
            FirebaseService::AppCheck => "https://firebaseappcheck.googleapis.com".to_owned(),
            FirebaseService::Ai => "https://firebasevertexai.googleapis.com".to_owned(),
        }
    }

    fn auth_service_url(&self, host: &str) -> String {
        match self.auth_base_url() {
            Some(base) => crate::transport::join_url(&base, host),
            None => format!("https://{host}"),
        }
    }
}

pub fn from_config(config: &JsonValue) -> Result<FirebaseOptions, FirebaseError> {
    let object = config
        .as_object()
        .ok_or_else(|| shape_error("the config is not a JSON object"))?;
    let string = |key: &str| -> Result<Option<String>, FirebaseError> {
        match object.get(key) {
            None | Some(JsonValue::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .map(Some)
                .ok_or_else(|| shape_error(format!("{key} is not a string"))),
        }
    };
    let emulator = match object.get("emulator") {
        None | Some(JsonValue::Null) => None,
        Some(value) => Some(
            value
                .as_object()
                .ok_or_else(|| shape_error("emulator is not an object"))?,
        ),
    };
    let endpoint = |product: &str| -> Result<Option<EmulatorEndpoint>, FirebaseError> {
        let value = emulator
            .and_then(|block| block.get(product))
            .filter(|value| !value.is_null());
        match value {
            None => Ok(None),
            Some(value) => {
                if !value.is_object() {
                    return Err(shape_error(format!("emulator.{product} is not an object")));
                }
                let host: Option<String> = match value.get("host") {
                    None | Some(JsonValue::Null) => None,
                    Some(host) => Some(
                        host.as_str()
                            .ok_or_else(|| {
                                shape_error(format!("emulator.{product}.host is not a string"))
                            })?
                            .to_owned(),
                    ),
                };
                let raw_port = value.get("port");
                let port = raw_port
                    .and_then(|port| port.as_u64())
                    .or_else(|| {
                        raw_port
                            .and_then(|port| port.as_f64())
                            .filter(|float| float.fract() == 0.0 && *float >= 0.0)
                            .map(|float| float as u64)
                    })
                    .ok_or_else(|| {
                        shape_error(format!("emulator.{product}.port is not a number"))
                    })?;
                Ok(Some(EmulatorEndpoint {
                    host,
                    port: u16::try_from(port).map_err(|_| {
                        shape_error(format!("emulator.{product}.port is out of range"))
                    })?,
                }))
            }
        }
    };
    let options = FirebaseOptions {
        api_key: string("apiKey")?.unwrap_or_default(),
        app_id: string("appId")?.unwrap_or_default(),
        project_id: string("projectId")?.unwrap_or_default(),
        database_url: string("databaseURL")?.or(string("databaseUrl")?),
        auth_url: string("authURL")?.or(string("authUrl")?),
        storage_bucket: string("storageBucket")?,
        auth_domain: string("authDomain")?,
        messaging_sender_id: string("messagingSenderId")?,
        measurement_id: string("measurementId")?,
        ios_client_id: string("iosClientId")?,
        android_client_id: string("androidClientId")?,
        ios_bundle_id: string("iosBundleId")?,
        app_group_id: string("appGroupId")?,
        deep_link_url_scheme: string("deepLinkURLScheme")?,
        tracking_id: string("trackingId")?,
        recaptcha_site_key: string("recaptchaSiteKey")?,
        emulator: EmulatorOptions {
            auth: endpoint("auth")?,
            database: endpoint("database")?,
            storage: endpoint("storage")?,
            firestore: endpoint("firestore")?,
            functions: endpoint("functions")?,
            data_connect: endpoint("dataConnect")?,
            keep_loopback: emulator
                .and_then(|block| block.get("keepLoopback"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
        },
    };
    options.validate()?;
    Ok(options)
}

fn shape_error(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(crate::error::INVALID_ARGUMENT, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"{
        "apiKey": "demo-nsh-fake-api-key",
        "appId": "1:000000000000:web:demo-nsh",
        "projectId": "demo-nsh",
        "databaseUrl": "http://10.9.9.9:17000",
        "authUrl": "http://10.9.9.8:17099",
        "storageBucket": "demo-nsh.firebasestorage.app",
        "emulator": {
            "auth": { "host": "127.0.0.1", "port": 19099 },
            "database": { "host": "127.0.0.1", "port": 19000 },
            "storage": { "port": 19199 }
        }
    }"#;

    #[test]
    fn from_config_reads_the_demo_fixture() {
        let config: JsonValue = serde_json::from_str(CONFIG).unwrap();
        let options = from_config(&config).unwrap();
        assert_eq!(options.project_id, "demo-nsh");
        assert_eq!(options.api_key, "demo-nsh-fake-api-key");
        assert_eq!(
            options.database_base_url(),
            Some("http://127.0.0.1:19000".to_owned())
        );
        assert_eq!(
            options.auth_base_url(),
            Some("http://127.0.0.1:19099".to_owned())
        );
        assert_eq!(
            options.storage_base_url(),
            Some("http://127.0.0.1:19199".to_owned())
        );
    }

    #[test]
    fn from_config_falls_back_to_the_document_urls_without_an_emulator_block() {
        let mut config: JsonValue = serde_json::from_str(CONFIG).unwrap();
        config["emulator"] = JsonValue::Null;
        let options = from_config(&config).unwrap();
        assert_eq!(
            options.database_base_url(),
            Some("http://10.9.9.9:17000".to_owned())
        );
        assert_eq!(
            options.auth_base_url(),
            Some("http://10.9.9.8:17099".to_owned())
        );
        assert_eq!(
            options.storage_base_url(),
            Some(
                "https://firebasestorage.googleapis.com/v0/b/demo-nsh.firebasestorage.app/o"
                    .to_owned()
            )
        );
    }

    #[test]
    fn from_config_rejects_wrong_shapes() {
        let not_an_object = from_config(&JsonValue::Null).unwrap_err();
        assert_eq!(not_an_object.code, crate::error::INVALID_ARGUMENT);

        let bad_api_key: JsonValue = serde_json::json!({ "projectId": "p", "apiKey": 7 });
        let error = from_config(&bad_api_key).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);

        let string_endpoint: JsonValue =
            serde_json::json!({ "projectId": "p", "emulator": { "database": "x" } });
        let error = from_config(&string_endpoint).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert_eq!(error.message, "emulator.database is not an object");

        let bad_port: JsonValue =
            serde_json::json!({ "projectId": "p", "emulator": { "database": { "port": "x" } } });
        let error = from_config(&bad_port).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert_eq!(error.message, "emulator.database.port is not a number");

        let out_of_range: JsonValue =
            serde_json::json!({ "projectId": "p", "emulator": { "database": { "port": 70000 } } });
        let error = from_config(&out_of_range).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert_eq!(error.message, "emulator.database.port is out of range");

        let bad_host: JsonValue = serde_json::json!(
            { "projectId": "p", "emulator": { "database": { "host": 19000, "port": 19000 } } }
        );
        let error = from_config(&bad_host).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert_eq!(error.message, "emulator.database.host is not a string");

        let float_out_of_range: JsonValue = serde_json::json!({ "projectId": "p", "emulator": { "database": { "port": 70000.0 } } });
        let error = from_config(&float_out_of_range).unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
        assert_eq!(error.message, "emulator.database.port is out of range");

        let no_project = from_config(&serde_json::json!({})).unwrap_err();
        assert_eq!(no_project.code, crate::error::INVALID_ARGUMENT);
    }

    #[test]
    fn a_json_float_port_is_taken_as_its_integer() {
        let config: JsonValue = serde_json::json!(
            { "projectId": "p", "emulator": { "database": { "host": "127.0.0.1", "port": 19000.0 } } }
        );
        let options = from_config(&config).unwrap();
        assert_eq!(
            options.database_base_url(),
            Some("http://127.0.0.1:19000".to_owned())
        );
    }

    #[test]
    fn an_explicit_null_host_is_absent() {
        let config: JsonValue = serde_json::json!(
            { "projectId": "p", "emulator": { "database": { "host": null, "port": 19000 } } }
        );
        let options = from_config(&config).unwrap();
        assert_eq!(
            options.database_base_url(),
            Some("http://127.0.0.1:19000".to_owned())
        );
    }

    #[test]
    fn demo_defaults_are_the_sandbox_suite() {
        let options = FirebaseOptions::demo();
        assert_eq!(options.project_id, "demo-nsh");
        assert_eq!(
            options.database_base_url(),
            Some("http://127.0.0.1:19000".to_owned())
        );
        assert_eq!(
            options.auth_base_url(),
            Some("http://127.0.0.1:19099".to_owned())
        );
        assert_eq!(
            options.storage_base_url(),
            Some("http://127.0.0.1:19199".to_owned())
        );
    }

    #[test]
    fn a_host_override_changes_the_endpoint_but_keeps_the_scheme() {
        let mut options = FirebaseOptions::demo();
        options.emulator.database = Some(EmulatorEndpoint {
            host: Some("10.0.0.2".to_owned()),
            port: 9001,
        });
        assert_eq!(
            options.database_base_url(),
            Some("http://10.0.0.2:9001".to_owned())
        );
    }

    #[test]
    fn without_emulator_switches_the_real_urls_stand() {
        let mut options = FirebaseOptions::demo();
        options.database_url = Some("http://10.9.9.9".to_owned());
        options.auth_url = Some("http://10.9.9.7".to_owned());
        options.emulator = EmulatorOptions::default();
        assert_eq!(
            options.database_base_url(),
            Some("http://10.9.9.9".to_owned())
        );
        assert_eq!(options.auth_base_url(), Some("http://10.9.9.7".to_owned()));
    }

    #[test]
    fn a_pasted_firebase_web_config_keeps_every_field() {
        let options = from_config(&serde_json::json!({
            "apiKey": "demo-nsh-fake-api-key",
            "appId": "1:000000000000:web:demo-nsh",
            "projectId": "demo-nsh",
            "databaseURL": "https://demo-nsh.firebaseio.test",
            "authDomain": "demo-nsh.firebaseapp.test",
            "messagingSenderId": "000000000000",
            "measurementId": "G-DEMO"
        }))
        .unwrap();
        assert_eq!(
            options.database_url.as_deref(),
            Some("https://demo-nsh.firebaseio.test")
        );
        assert_eq!(
            options.auth_domain.as_deref(),
            Some("demo-nsh.firebaseapp.test")
        );
        assert_eq!(options.messaging_sender_id.as_deref(), Some("000000000000"));
        assert_eq!(options.measurement_id.as_deref(), Some("G-DEMO"));
    }

    #[test]
    fn debug_output_never_holds_the_api_key() {
        let shown = format!("{:?}", FirebaseOptions::demo());
        assert!(shown.contains("demo-nsh"));
        assert!(!shown.contains("demo-nsh-fake-api-key"));
    }

    #[test]
    fn production_options_reach_google_without_any_url() {
        let options = FirebaseOptions {
            project_id: "demo-nsh".to_owned(),
            ..FirebaseOptions::default()
        };
        let url = |service| options.service_url(service, "us-central1");
        assert_eq!(
            url(FirebaseService::IdentityToolkit),
            "https://identitytoolkit.googleapis.com"
        );
        assert_eq!(
            url(FirebaseService::SecureToken),
            "https://securetoken.googleapis.com"
        );
        assert_eq!(
            url(FirebaseService::Database),
            "https://demo-nsh-default-rtdb.firebaseio.com"
        );
        assert_eq!(
            url(FirebaseService::Functions),
            "https://us-central1-demo-nsh.cloudfunctions.net"
        );
        assert_eq!(
            url(FirebaseService::Firestore),
            "https://firestore.googleapis.com"
        );
    }

    #[test]
    fn emulated_services_keep_the_emulator_layout() {
        let mut options = FirebaseOptions::demo();
        options
            .emulator
            .connect(EmulatedService::Functions, EmulatorEndpoint::new(15_001));
        assert_eq!(
            options.service_url(FirebaseService::SecureToken, "us-central1"),
            "http://127.0.0.1:19099/securetoken.googleapis.com"
        );
        assert_eq!(
            options.service_url(FirebaseService::Functions, "europe-west1"),
            "http://127.0.0.1:15001/demo-nsh/europe-west1"
        );
    }

    #[test]
    fn an_emulator_connected_on_android_is_the_developers_machine_unless_told_otherwise() {
        let mut emulator = FirebaseOptions::demo().emulator;
        let functions = EmulatedService::Functions;
        emulator.connect_on(functions, EmulatorEndpoint::new(15_001), true);
        assert_eq!(
            emulator.url(functions).as_deref(),
            Some("http://10.0.2.2:15001")
        );
        assert_eq!(
            emulator.url(EmulatedService::Auth).as_deref(),
            Some("http://127.0.0.1:19099")
        );
        emulator.keep_loopback = true;
        emulator.connect_on(functions, EmulatorEndpoint::new(15_001), true);
        assert_eq!(
            emulator.url(functions).as_deref(),
            Some("http://127.0.0.1:15001")
        );
    }

    #[test]
    fn an_empty_project_id_is_invalid() {
        let error = FirebaseOptions::default().validate().unwrap_err();
        assert_eq!(error.code, crate::error::INVALID_ARGUMENT);
    }
}
