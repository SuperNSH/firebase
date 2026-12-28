use std::{future::Future, time::Duration};

use nsh_core::{
    platform::HttpRequest,
    prelude::{app_info, timer, try_os},
};
use nsh_firebase_core::{
    AuthScheme, FirebaseService, RequestHeaderOptions,
    error::TIMEOUT,
    join_url, send_within,
    stream::{Connection, StreamEvent, StreamRequest},
    wire_gen::codes::ai as codes,
};
use serde_json::Value as JsonValue;

use crate::{
    ai::AI,
    error::{AIError, server_error},
    requests::RequestOptions,
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(180);

type Headers = Vec<(String, String)>;

pub(crate) struct ModelCall<'a> {
    pub resource: &'a str,
    pub task: &'a str,
    pub body: JsonValue,
    pub options: &'a RequestOptions,
}

pub(crate) fn require_options(ai: &AI) -> Result<(), AIError> {
    let options = &ai.app.options;
    let missing = [
        (&options.api_key, codes::NO_API_KEY, "apiKey"),
        (&options.project_id, codes::NO_PROJECT_ID, "projectId"),
        (&options.app_id, codes::NO_APP_ID, "appId"),
    ];
    match missing.iter().find(|(value, ..)| value.is_empty()) {
        Some((_, code, name)) => Err(AIError::new(
            code,
            format!("the Firebase options have no {name}"),
        )),
        None => Ok(()),
    }
}

pub(crate) fn service_url(ai: &AI) -> String {
    ai.app.service_url(FirebaseService::Ai, "")
}

pub(crate) fn timeout_of(options: &RequestOptions) -> Duration {
    options
        .timeout
        .filter(|timeout| !timeout.is_zero())
        .unwrap_or(DEFAULT_TIMEOUT)
}

pub(crate) async fn bounded<T>(
    what: &str,
    limit: Duration,
    work: impl Future<Output = T>,
) -> Result<T, AIError> {
    tokio::select! {
        biased;
        value = work => Ok(value),
        () = timer(limit) => Err(AIError::new(
            TIMEOUT,
            format!("{what} timed out after {} ms", limit.as_millis()),
        )),
    }
}

pub(crate) async fn identity_headers(ai: &AI) -> Result<Headers, AIError> {
    let request = RequestHeaderOptions {
        auth: Some(AuthScheme::Firebase),
        limited_use_app_check: ai.options.use_limited_use_app_check_tokens,
        ..RequestHeaderOptions::default()
    };
    let mut headers = ai.app.request_headers(request).await?;
    if ai.app.automatic_data_collection_enabled() {
        headers.push(("X-Firebase-Appid".to_owned(), ai.app.options.app_id.clone()));
        let version = try_os().and_then(|_| app_info()?.version);
        if let Some(version) = version
            && cfg!(not(target_arch = "wasm32"))
        {
            headers.push(("X-Firebase-AppVersion".to_owned(), version));
        }
    }
    Ok(headers)
}

async fn prepare(ai: &AI, call: &ModelCall<'_>, query: &str) -> Result<(String, Headers), AIError> {
    let options = &ai.app.options;
    let base = call
        .options
        .base_url
        .clone()
        .unwrap_or_else(|| service_url(ai));
    let path = ai.backend().path(&options.project_id);
    let url = join_url(
        &base,
        &format!("{path}/{}:{}{query}", call.resource, call.task),
    );
    let mut headers = identity_headers(ai).await?;
    headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    headers.push(("x-goog-api-key".to_owned(), options.api_key.clone()));
    Ok((url, headers))
}

pub(crate) fn parse_message(text: &str) -> Result<JsonValue, AIError> {
    match serde_json::from_str(text) {
        Ok(message @ JsonValue::Object(_)) if message.get("error").is_some() => {
            Err(server_error(None, &message))
        }
        Ok(message @ JsonValue::Object(_)) => Ok(message),
        _ => Err(AIError::new(
            codes::PARSE_FAILED,
            "the service sent a response that is not JSON",
        )),
    }
}

pub(crate) fn read_message<T: serde::de::DeserializeOwned>(
    message: JsonValue,
) -> Result<T, AIError> {
    serde_json::from_value(message).map_err(|_| {
        AIError::new(
            codes::PARSE_FAILED,
            "the service sent a response of another shape",
        )
    })
}

pub(crate) async fn call_model(ai: &AI, call: ModelCall<'_>) -> Result<JsonValue, AIError> {
    let (url, headers) = prepare(ai, &call, "").await?;
    let mut request = HttpRequest::post(url, call.body.to_string().into_bytes());
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = send_within(request, timeout_of(call.options)).await?;
    if !response.ok() {
        let body = serde_json::from_str(&response.text()).unwrap_or_default();
        return Err(server_error(Some(response.status()), &body));
    }
    parse_message(&response.text())
}

pub(crate) async fn stream_model(ai: &AI, call: ModelCall<'_>) -> Result<Messages, AIError> {
    let (url, headers) = prepare(ai, &call, "?alt=sse").await?;
    let mut request = StreamRequest::new("POST", &url)
        .body(call.body.to_string())
        .idle_timeout(timeout_of(call.options));
    request.headers = headers;
    let mut messages = Messages {
        connection: ai.transport.http(request),
        timeout: timeout_of(call.options),
        buffer: Vec::new(),
    };
    match messages.event().await? {
        StreamEvent::Opened { status } if (200..300).contains(&status) => Ok(messages),
        StreamEvent::Opened { status } => {
            while let StreamEvent::Chunk(chunk) = messages.event().await? {
                messages.buffer.extend(chunk);
            }
            let body = serde_json::from_slice(&messages.buffer).unwrap_or_default();
            Err(server_error(Some(status), &body))
        }
        StreamEvent::Failed(error) => Err(error.into()),
        _ => Err(AIError::new(
            codes::RESPONSE_ERROR,
            "the service sent no response stream",
        )),
    }
}

pub(crate) struct Messages {
    connection: Connection,
    timeout: Duration,
    buffer: Vec<u8>,
}

impl Messages {
    pub async fn next(&mut self) -> Result<Option<JsonValue>, AIError> {
        loop {
            while let Some(event) = take_event(&mut self.buffer) {
                if let Some(message) = event_message(&event)? {
                    return Ok(Some(message));
                }
            }
            match self.event().await? {
                StreamEvent::Chunk(chunk) => self.buffer.extend(chunk),
                StreamEvent::Failed(error) => return Err(error.into()),
                StreamEvent::Closed { .. } if self.buffer.is_empty() => return Ok(None),
                StreamEvent::Closed { .. } => {
                    let last = std::mem::take(&mut self.buffer);
                    return event_message(&last);
                }
                _ => {}
            }
        }
    }

    async fn event(&mut self) -> Result<StreamEvent, AIError> {
        let next = bounded("the response stream", self.timeout, self.connection.next()).await?;
        Ok(next.unwrap_or(StreamEvent::Closed {
            code: 0,
            reason: String::new(),
        }))
    }
}

fn take_event(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let ends: [&[u8]; 3] = [b"\r\n\r\n", b"\n\n", b"\r\r"];
    let (start, length) = ends
        .iter()
        .filter_map(|end| {
            let start = buffer
                .windows(end.len())
                .position(|window| window == *end)?;
            Some((start, end.len()))
        })
        .min()?;
    let mut event: Vec<u8> = buffer.drain(..start + length).collect();
    event.truncate(start);
    Some(event)
}

fn event_message(event: &[u8]) -> Result<Option<JsonValue>, AIError> {
    let text = String::from_utf8_lossy(event);
    let is_ignored = |line: &str| {
        line.is_empty()
            || [":", "event:", "id:", "retry:"]
                .iter()
                .any(|field| line.starts_with(field))
    };
    let mut lines = text
        .split(['\n', '\r'])
        .filter(|line| !is_ignored(line))
        .peekable();
    if lines.peek().is_none() {
        return Ok(None);
    }
    let data: Vec<&str> = lines
        .filter_map(|line| line.strip_prefix("data:"))
        .collect();
    parse_message(&data.join("\n")).map(Some)
}
