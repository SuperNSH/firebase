use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use nsh_firebase_core::{
    FirebaseError, lock,
    wire_gen::{
        PerfStartHttpMetric, PerfStartHttpMetricArgs, PerfStopHttpMetric, PerfStopHttpMetricArgs,
    },
};

use crate::{
    attributes::{Attributes, invalid},
    event::{NetworkEvent, next_event_id, redact_url, split_host_path},
    perf::{PerfRecord, Perfmon},
    run::Run,
};

const METHODS: [&str; 9] = [
    "CONNECT", "DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE",
];

#[derive(Default, Clone)]
struct Response {
    code: Option<i64>,
    request_bytes: Option<u64>,
    response_bytes: Option<u64>,
    content_type: Option<String>,
}

pub struct HttpMetric {
    perfmon: Arc<Perfmon>,
    url: String,
    method: String,
    run: Run,
    response: Mutex<Response>,
    attributes: Attributes,
}

impl HttpMetric {
    pub(crate) fn new(perfmon: Arc<Perfmon>, url: &str, method: &str) -> Arc<Self> {
        Arc::new(Self {
            perfmon,
            url: redact_url(url),
            method: method.to_ascii_uppercase(),
            run: Run::default(),
            response: Mutex::default(),
            attributes: Attributes::default(),
        })
    }

    pub async fn start(&self) -> Result<(), FirebaseError> {
        if !METHODS.contains(&self.method.as_str()) {
            return Err(invalid("an HTTP metric needs an HTTP method"));
        }
        let Some(begun) = self.run.begin() else {
            return Ok(());
        };
        let args = PerfStartHttpMetricArgs {
            url: self.url.clone(),
            method: self.method.clone(),
        };
        let reply = self.perfmon.native::<PerfStartHttpMetric>(&args).await;
        self.run
            .started(begun, reply.map(|reply| reply.map(|reply| reply.id)))
    }

    pub fn set_http_response_code(&self, code: i64) {
        lock(&self.response).code = Some(code);
    }

    pub fn set_request_payload_size(&self, bytes: u64) {
        lock(&self.response).request_bytes = Some(bytes);
    }

    pub fn set_response_payload_size(&self, bytes: u64) {
        lock(&self.response).response_bytes = Some(bytes);
    }

    pub fn set_response_content_type(&self, content_type: &str) {
        lock(&self.response).content_type = Some(content_type.to_owned());
    }

    pub fn put_attribute(
        &self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), FirebaseError> {
        self.attributes.put(name.into(), value.into())
    }

    pub fn get_attribute(&self, name: &str) -> Option<String> {
        self.attributes.get(name)
    }

    pub fn get_attributes(&self) -> BTreeMap<String, String> {
        self.attributes.all()
    }

    pub fn remove_attribute(&self, name: &str) {
        self.attributes.remove(name);
    }

    pub async fn stop(&self) -> Result<(), FirebaseError> {
        let Some(ended) = self.run.end()? else {
            return Ok(());
        };
        let response = lock(&self.response).clone();
        let (host, path) = split_host_path(&self.url);
        let record = PerfRecord::Http {
            event: NetworkEvent {
                id: next_event_id(),
                method: self.method.clone(),
                url: self.url.clone(),
                host,
                path,
                status: response.code,
                started_at_ms: ended.started_at_ms,
                duration_ms: ended.duration_ms,
                ttfb_ms: None,
                request_bytes: response.request_bytes,
                response_bytes: response.response_bytes,
                error: None,
                initiator: None,
            },
        };
        let Some(id) = ended.native_id else {
            return self.perfmon.deliver(record).await;
        };
        self.perfmon.keep(record);
        let bytes = |count: Option<u64>| count.and_then(|count| i64::try_from(count).ok());
        let attributes = self.get_attributes();
        let args = PerfStopHttpMetricArgs {
            id,
            response_code: response.code,
            request_bytes: bytes(response.request_bytes),
            response_bytes: bytes(response.response_bytes),
            content_type: response.content_type,
            attributes: (!attributes.is_empty()).then_some(attributes),
        };
        self.perfmon
            .required::<PerfStopHttpMetric>(&args)
            .await
            .map(drop)
    }
}
