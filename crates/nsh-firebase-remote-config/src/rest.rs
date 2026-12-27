use std::{collections::BTreeMap, sync::Arc};

use nsh_core::{
    platform::{HttpRequest, Os},
    prelude::{app_info, locale, locale_settings, os_version, try_os, untracked},
};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, FirebaseService, RequestHeaderOptions, SDK_VERSION, join_url, send,
};
use nsh_firebase_installations::Installations;
use serde_json::{Value as JsonValue, json};

use crate::{codes::FETCH_FAILED, state::FetchResponse, validate::value_string};

pub(crate) const DEFAULT_NAMESPACE: &str = "firebase";

pub(crate) struct FetchReply {
    pub response: FetchResponse,
    pub retry_after_ms: u64,
}

pub(crate) async fn google_headers(
    app: &FirebaseApp,
) -> Result<Vec<(String, String)>, FirebaseError> {
    let mut headers = app.request_headers(RequestHeaderOptions::default()).await?;
    headers.retain(|(name, _)| name != "X-Firebase-AppCheck");
    for name in ["Content-Type", "Accept"] {
        headers.push((name.to_owned(), "application/json".to_owned()));
    }
    Ok(headers)
}

pub(crate) fn namespace_url(
    app: &FirebaseApp,
    service: FirebaseService,
    namespace: &str,
    verb: &str,
) -> String {
    let project = &app.options.project_id;
    let key = &app.options.api_key;
    let path = format!("v1/projects/{project}/namespaces/{namespace}:{verb}?key={key}");
    join_url(&app.service_url(service, ""), &path)
}

fn add_device_fields(body: &mut JsonValue) {
    let Some(os) = try_os() else {
        return;
    };
    if let Some(info) = app_info() {
        if let Some(version) = info.version {
            body["app_version"] = json!(version);
        }
        if let Some(build) = info.build {
            body["app_build"] = json!(build.to_string());
        }
        if let Some(id) = info.id {
            body["package_name"] = json!(id);
        }
    }
    let (major, minor) = untracked(os_version);
    if (major, minor) != (0, 0) {
        body["platform_version"] = json!(if os == Os::Android {
            major.to_string()
        } else {
            format!("{major}.{minor}")
        });
    }
    let (locale, settings) = untracked(|| (locale(), locale_settings()));
    body["language_code"] = json!(locale.as_str());
    body["time_zone"] = json!(settings.time_zone.as_str());
    if let Some(region) = locale.region() {
        body["country_code"] = json!(region);
    }
}

pub(crate) async fn fetch(
    app: &FirebaseApp,
    installations: &Arc<Installations>,
    namespace: &str,
    e_tag: Option<&str>,
    signals: &BTreeMap<String, String>,
) -> Result<FetchReply, FirebaseError> {
    let id = installations.get_id().await?;
    let token = installations.get_token(false).await?;
    let mut body = json!({
        "sdk_version": SDK_VERSION,
        "app_instance_id": id,
        "app_instance_id_token": token,
        "app_id": app.options.app_id,
    });
    add_device_fields(&mut body);
    if !signals.is_empty() {
        body["custom_signals"] = json!(signals);
    }
    let url = namespace_url(app, FirebaseService::RemoteConfig, namespace, "fetch");
    let mut request = HttpRequest::post(url, body.to_string());
    request.headers = google_headers(app).await?;
    let request = request.header("If-None-Match", e_tag.unwrap_or("*"));
    let reply = send(request).await?;
    let retry_after = reply
        .header("Retry-After")
        .and_then(|seconds| seconds.trim().parse::<u64>().ok());
    Ok(FetchReply {
        response: match reply.status() {
            200 => parse_fetch_body(&reply.text(), reply.header("ETag"))?,
            status => just(status),
        },
        retry_after_ms: retry_after.unwrap_or(0).saturating_mul(1000),
    })
}

fn just(status: u16) -> FetchResponse {
    FetchResponse {
        status,
        ..FetchResponse::default()
    }
}

fn parse_fetch_body(text: &str, e_tag: Option<&str>) -> Result<FetchResponse, FirebaseError> {
    let body: JsonValue = serde_json::from_str(text)
        .ok()
        .filter(JsonValue::is_object)
        .ok_or_else(|| FirebaseError::new(FETCH_FAILED, "the Remote Config reply is not JSON"))?;
    let state = body["state"].as_str().unwrap_or_default();
    match state {
        "INSTANCE_STATE_UNSPECIFIED" => return Ok(just(500)),
        "NO_CHANGE" => return Ok(just(304)),
        _ => {}
    }
    let is_empty = matches!(state, "NO_TEMPLATE" | "EMPTY_CONFIG");
    let list = |name: &str| match &body[name] {
        JsonValue::Array(items) if !is_empty => items.clone(),
        _ => Vec::new(),
    };
    let config = match &body["entries"] {
        JsonValue::Object(entries) if !is_empty => entries
            .iter()
            .map(|(key, value)| (key.clone(), value_string(value)))
            .collect(),
        _ => BTreeMap::new(),
    };
    Ok(FetchResponse {
        status: 200,
        e_tag: e_tag.map(str::to_owned),
        config: Some(config),
        template_version: value_string(&body["templateVersion"]).parse().unwrap_or(0),
        experiments: list("experimentDescriptions"),
        rollouts: list("rolloutMetadata"),
    })
}
