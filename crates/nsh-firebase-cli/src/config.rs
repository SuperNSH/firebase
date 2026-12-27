use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Deserialize)]
struct GoogleServices {
    project_info: ProjectInfo,
    #[serde(default)]
    client: Vec<Client>,
}

#[derive(Deserialize)]
struct ProjectInfo {
    project_number: String,
    project_id: String,
    storage_bucket: Option<String>,
    firebase_url: Option<String>,
}

#[derive(Deserialize)]
struct Client {
    client_info: ClientInfo,
    #[serde(default)]
    oauth_client: Vec<OauthClient>,
    #[serde(default)]
    api_key: Vec<ApiKey>,
    #[serde(default)]
    services: Services,
}

#[derive(Deserialize)]
struct ClientInfo {
    mobilesdk_app_id: String,
    android_client_info: Option<AndroidClientInfo>,
}

#[derive(Deserialize)]
struct AndroidClientInfo {
    package_name: String,
}

#[derive(Deserialize)]
struct OauthClient {
    client_id: String,
    client_type: u32,
}

#[derive(Deserialize)]
struct ApiKey {
    current_key: String,
}

#[derive(Default, Deserialize)]
struct Services {
    #[serde(default)]
    appinvite_service: AppInvite,
}

#[derive(Default, Deserialize)]
struct AppInvite {
    #[serde(default)]
    other_platform_oauth_client: Vec<OauthClient>,
}

const WEB_CLIENT: u32 = 3;

pub(crate) fn google_services(
    path: &Path,
    package: Option<&str>,
) -> Result<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let Ok(config) = serde_json::from_str::<GoogleServices>(&text) else {
        bail!("{} is not a google-services.json file", path.display());
    };
    let package = package.context("nsh.json has no `id`, which names the Android package")?;
    let names = |client: &Client| {
        let info = client.client_info.android_client_info.as_ref();
        info.map(|info| info.package_name.clone())
    };
    let Some(client) = config
        .client
        .iter()
        .find(|client| names(client).as_deref() == Some(package))
    else {
        let known: Vec<String> = config.client.iter().filter_map(names).collect();
        bail!(
            "{} has no client for `{package}`; it has {}",
            path.display(),
            known.join(", ")
        );
    };
    let key = client.api_key.first().with_context(|| {
        format!(
            "{}: the client of `{package}` has no API key",
            path.display()
        )
    })?;
    let web_client = client
        .oauth_client
        .iter()
        .chain(
            &client
                .services
                .appinvite_service
                .other_platform_oauth_client,
        )
        .find(|oauth| oauth.client_type == WEB_CLIENT)
        .map(|oauth| oauth.client_id.clone());
    let values = [
        (
            "google_app_id",
            Some(client.client_info.mobilesdk_app_id.clone()),
        ),
        (
            "gcm_defaultSenderId",
            Some(config.project_info.project_number),
        ),
        ("google_api_key", Some(key.current_key.clone())),
        (
            "google_crash_reporting_api_key",
            Some(key.current_key.clone()),
        ),
        ("project_id", Some(config.project_info.project_id)),
        ("google_storage_bucket", config.project_info.storage_bucket),
        ("firebase_database_url", config.project_info.firebase_url),
        ("default_web_client_id", web_client),
    ];
    Ok(values
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)))
        .collect())
}

const APPLE_KEYS: &[(&str, &str, bool)] = &[
    ("API_KEY", "apiKey", true),
    ("GOOGLE_APP_ID", "appId", true),
    ("PROJECT_ID", "projectId", true),
    ("GCM_SENDER_ID", "messagingSenderId", false),
    ("STORAGE_BUCKET", "storageBucket", false),
    ("DATABASE_URL", "databaseURL", false),
    ("CLIENT_ID", "clientId", false),
    ("BUNDLE_ID", "bundleId", false),
];

pub(crate) fn google_service_info(path: &Path, bundle: Option<&str>) -> Result<Value> {
    let Ok(plist) = plist::Value::from_file(path) else {
        bail!("{} is not a property list that can be read", path.display());
    };
    let text = |key: &str| plist.as_dictionary()?.get(key)?.as_string();
    let mut options = Map::new();
    for (key, option, required) in APPLE_KEYS {
        match text(key) {
            Some(value) => {
                options.insert((*option).to_owned(), json!(value));
            }
            None if *required => bail!("{} has no {key}", path.display()),
            None => {}
        }
    }
    if let (Some(listed), Some(bundle)) = (text("BUNDLE_ID"), bundle)
        && listed != bundle
    {
        bail!(
            "{} is for `{listed}`, and the app is `{bundle}`",
            path.display()
        );
    }
    Ok(Value::Object(options))
}

pub(crate) const APPLE_SIGN_IN: &str = "com.apple.developer.applesignin";
pub(crate) const GAME_CENTER: &str = "com.apple.developer.game-center";
pub(crate) const APP_ID_SCHEME_PREFIX: &str = "app-1-";

pub(crate) fn app_id_scheme(app_id: &str) -> String {
    format!("app-{}", app_id.replace(':', "-"))
}
