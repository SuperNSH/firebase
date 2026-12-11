use std::{
    collections::{BTreeMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use nsh_core::platform::HttpRequest;
use nsh_firebase_core::{
    FirebaseError, FirebaseHost, call, default_host,
    error::{HOST_ERROR, UNAVAILABLE},
    is_native_supported, lock,
    wire::WireCall,
    wire_gen::{
        Empty, PerfIsCollectionEnabled, PerfRecordHttpMetric, PerfRecordHttpMetricArgs,
        PerfSetCollectionEnabled, PerfSetCollectionEnabledArgs, PerfSetInstrumentationEnabled,
        PerfSetInstrumentationEnabledArgs, PerfStartTrace,
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    event::{NetworkEvent, redact_url},
    metric::HttpMetric,
    trace::{ScreenTrace, Trace},
};

const RECORDS_CAPACITY: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PerfRecord {
    Trace(TraceRecord),
    Http {
        #[serde(flatten)]
        event: NetworkEvent,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceRecord {
    pub name: String,
    pub started_at_ms: i64,
    pub duration_ms: f64,
    pub metrics: BTreeMap<String, f64>,
    pub attributes: BTreeMap<String, String>,
}

pub trait PerfTransport: Send + Sync {
    fn send<'a>(
        &'a self,
        records: Vec<PerfRecord>,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>>;

    fn flush<'a>(&'a self) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        Box::pin(async move { Ok(()) })
    }
}

pub struct BatchingTransport {
    inner: Arc<dyn PerfTransport>,
    max_batch: usize,
    queue: Mutex<Vec<PerfRecord>>,
}

impl BatchingTransport {
    pub fn new(inner: Arc<dyn PerfTransport>, max_batch: usize) -> Self {
        Self {
            inner,
            max_batch: max_batch.max(1),
            queue: Mutex::new(Vec::new()),
        }
    }

    pub fn queued(&self) -> Vec<PerfRecord> {
        lock(&self.queue).clone()
    }
}

impl PerfTransport for BatchingTransport {
    fn send<'a>(
        &'a self,
        mut records: Vec<PerfRecord>,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        Box::pin(async move {
            let full = {
                let mut queue = lock(&self.queue);
                queue.append(&mut records);
                queue.len() >= self.max_batch
            };
            if full { self.flush().await } else { Ok(()) }
        })
    }

    fn flush<'a>(&'a self) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        Box::pin(async move {
            let drained: Vec<PerfRecord> = std::mem::take(&mut *lock(&self.queue));
            if drained.is_empty() {
                return Ok(());
            }
            self.inner.send(drained).await
        })
    }
}

pub struct HttpLineTransport {
    url: String,
}

impl HttpLineTransport {
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into() }
    }
}

impl PerfTransport for HttpLineTransport {
    fn send<'a>(
        &'a self,
        records: Vec<PerfRecord>,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        Box::pin(async move {
            if records.is_empty() {
                return Ok(());
            }
            let lines: Result<Vec<String>, _> = records.iter().map(serde_json::to_string).collect();
            let body = lines
                .map_err(|error| {
                    FirebaseError::new(
                        nsh_firebase_core::error::INVALID_ARGUMENT,
                        error.to_string(),
                    )
                })?
                .join("\n");
            let request = HttpRequest::post(&self.url, body.into_bytes())
                .header("content-type", "application/x-ndjson");
            let response = nsh_firebase_core::send(request).await?;
            if response.ok() {
                Ok(())
            } else {
                Err(FirebaseError::new(
                    nsh_firebase_core::error::NETWORK,
                    format!("the sink answered {}", response.status()),
                ))
            }
        })
    }
}

static DEFAULT: Mutex<Option<Arc<Perfmon>>> = Mutex::new(None);

pub fn get_performance() -> Arc<Perfmon> {
    Arc::clone(lock(&DEFAULT).get_or_insert_with(|| Perfmon::new(default_host(), None)))
}

pub async fn is_supported() -> bool {
    is_native_supported(PerfStartTrace::NAME).await
}

pub struct Perfmon {
    host: Arc<dyn FirebaseHost>,
    transport: Option<Arc<dyn PerfTransport>>,
    records: Mutex<VecDeque<PerfRecord>>,
}

impl Perfmon {
    pub fn new(
        host: Arc<dyn FirebaseHost>,
        transport: Option<Arc<dyn PerfTransport>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            host,
            transport,
            records: Mutex::new(VecDeque::with_capacity(RECORDS_CAPACITY)),
        })
    }

    pub fn trace(self: &Arc<Self>, name: &str) -> Arc<Trace> {
        Trace::new(Arc::clone(self), name)
    }

    pub async fn start_trace(self: &Arc<Self>, name: &str) -> Result<Arc<Trace>, FirebaseError> {
        let trace = self.trace(name);
        trace.start().await?;
        Ok(trace)
    }

    pub fn http_metric(self: &Arc<Self>, url: &str, method: &str) -> Arc<HttpMetric> {
        HttpMetric::new(Arc::clone(self), url, method)
    }

    pub fn screen_trace(self: &Arc<Self>, name: &str) -> Arc<ScreenTrace> {
        ScreenTrace::new(Arc::clone(self), name)
    }

    pub async fn start_screen_trace(
        self: &Arc<Self>,
        name: &str,
    ) -> Result<Arc<ScreenTrace>, FirebaseError> {
        let trace = self.screen_trace(name);
        trace.start().await?;
        Ok(trace)
    }

    pub async fn record_http_metric(&self, event: NetworkEvent) -> Result<(), FirebaseError> {
        let event = NetworkEvent {
            url: redact_url(&event.url),
            ..event
        };
        let bytes = |count: Option<u64>| count.and_then(|count| i64::try_from(count).ok());
        let args = PerfRecordHttpMetricArgs {
            url: event.url.clone(),
            method: event.method.clone(),
            status: event.status,
            started_at_ms: Some(event.started_at_ms),
            duration_ms: Some(event.duration_ms),
            request_bytes: bytes(event.request_bytes),
            response_bytes: bytes(event.response_bytes),
        };
        let record = PerfRecord::Http { event };
        if self.native::<PerfRecordHttpMetric>(&args).await?.is_some() {
            self.keep(record);
            return Ok(());
        }
        self.deliver(record).await
    }

    pub async fn set_performance_collection_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        self.required::<PerfSetCollectionEnabled>(&PerfSetCollectionEnabledArgs { enabled })
            .await
            .map(drop)
    }

    pub async fn is_performance_collection_enabled(&self) -> Result<bool, FirebaseError> {
        let reply = self.required::<PerfIsCollectionEnabled>(&Empty {}).await?;
        Ok(reply.enabled)
    }

    pub async fn set_instrumentation_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        self.required::<PerfSetInstrumentationEnabled>(&PerfSetInstrumentationEnabledArgs {
            enabled,
        })
        .await
        .map(drop)
    }

    pub fn records(&self) -> Vec<PerfRecord> {
        lock(&self.records).iter().cloned().collect()
    }

    pub async fn flush(&self) -> Result<(), FirebaseError> {
        match &self.transport {
            Some(transport) => transport.flush().await,
            None => Ok(()),
        }
    }

    pub(crate) async fn required<C: WireCall>(
        &self,
        args: &C::Args,
    ) -> Result<C::Reply, FirebaseError> {
        self.native::<C>(args).await?.ok_or_else(|| {
            FirebaseError::new(
                UNAVAILABLE,
                format!("{} needs the Firebase Performance SDK", C::NAME),
            )
        })
    }

    pub(crate) async fn native<C: WireCall>(
        &self,
        args: &C::Args,
    ) -> Result<Option<C::Reply>, FirebaseError> {
        match call::<C>(&*self.host, args).await {
            Ok(reply) => Ok(Some(reply)),
            Err(error) if is_unhandled(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn deliver(&self, record: PerfRecord) -> Result<(), FirebaseError> {
        self.keep(record.clone());
        match &self.transport {
            Some(transport) => transport.send(vec![record]).await,
            None => Ok(()),
        }
    }

    pub(crate) fn keep(&self, record: PerfRecord) {
        let mut records = lock(&self.records);
        while records.len() >= RECORDS_CAPACITY {
            records.pop_front();
        }
        records.push_back(record);
    }
}

fn is_unhandled(error: &FirebaseError) -> bool {
    error.code == UNAVAILABLE || (error.code == HOST_ERROR && error.message.contains("handles no "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as JsonValue, json};

    fn event(id: &str, host: &str, duration_ms: f64) -> NetworkEvent {
        NetworkEvent {
            id: id.to_owned(),
            method: "GET".to_owned(),
            url: format!("http://{host}/a"),
            host: host.to_owned(),
            path: "/a".to_owned(),
            status: Some(200),
            started_at_ms: 1,
            duration_ms,
            ttfb_ms: None,
            request_bytes: None,
            response_bytes: None,
            error: None,
            initiator: Some("firebase-fetch".to_owned()),
        }
    }

    #[test]
    fn an_http_record_flattens_the_event_into_one_collector_line() {
        let record = PerfRecord::Http {
            event: event("e1", "api.test", 12.5),
        };
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["type"], "http");
        assert_eq!(value["id"], "e1");
        assert_eq!(value["host"], "api.test");
        assert_eq!(value["durationMs"], 12.5);
        let back: PerfRecord = serde_json::from_value(value).unwrap();
        assert_eq!(back, record);
    }

    #[test]
    fn a_trace_record_names_its_metrics_and_attributes() {
        let record = PerfRecord::Trace(TraceRecord {
            name: "screen-load".to_owned(),
            started_at_ms: 1000,
            duration_ms: 250.0,
            metrics: BTreeMap::from([("first_paint".to_owned(), 80.0)]),
            attributes: BTreeMap::from([("screen".to_owned(), "monitor".to_owned())]),
        });
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "trace",
                "name": "screen-load",
                "startedAtMs": 1000,
                "durationMs": 250.0,
                "metrics": { "first_paint": 80.0 },
                "attributes": { "screen": "monitor" },
            })
        );
    }

    #[derive(Default)]
    struct RecordingTransport {
        batches: Mutex<Vec<Vec<PerfRecord>>>,
        flushed: Mutex<Vec<usize>>,
    }

    impl RecordingTransport {
        fn sent(&self) -> Vec<PerfRecord> {
            self.batches
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .cloned()
                .collect()
        }
    }

    impl PerfTransport for RecordingTransport {
        fn send<'a>(
            &'a self,
            records: Vec<PerfRecord>,
        ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
            Box::pin(async move {
                self.batches.lock().unwrap().push(records);
                Ok(())
            })
        }

        fn flush<'a>(&'a self) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
            let count = self.batches.lock().unwrap().len();
            Box::pin(async move {
                self.flushed.lock().unwrap().push(count);
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn the_batching_transport_flushes_at_the_batch_size_and_on_flush() {
        let inner = Arc::new(RecordingTransport::default());
        let batching = BatchingTransport::new(inner.clone(), 2);

        batching
            .send(vec![PerfRecord::Http {
                event: event("e1", "api.test", 1.0),
            }])
            .await
            .unwrap();
        assert!(
            inner.sent().is_empty(),
            "below the batch size nothing is sent"
        );
        assert_eq!(batching.queued().len(), 1);

        batching
            .send(vec![PerfRecord::Http {
                event: event("e2", "api.test", 2.0),
            }])
            .await
            .unwrap();
        assert_eq!(inner.sent().len(), 2);
        assert!(batching.queued().is_empty());

        batching
            .send(vec![PerfRecord::Http {
                event: event("e3", "api.test", 3.0),
            }])
            .await
            .unwrap();
        batching.flush().await.unwrap();
        assert_eq!(inner.sent().len(), 3);
        assert!(inner.flushed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_empty_flush_sends_nothing() {
        let inner = Arc::new(RecordingTransport::default());
        let batching = BatchingTransport::new(inner.clone(), 4);
        batching.flush().await.unwrap();
        assert!(inner.sent().is_empty());
        assert!(inner.flushed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn without_a_native_tier_records_go_to_the_transport() {
        let transport = Arc::new(RecordingTransport::default());
        let perfmon = Perfmon::new(
            Arc::new(nsh_firebase_core::PureHost),
            Some(transport.clone()),
        );
        perfmon
            .record_http_metric(event("e1", "api.test", 5.0))
            .await
            .unwrap();
        assert_eq!(transport.sent().len(), 1);
        assert_eq!(perfmon.records().len(), 1);
    }

    struct Answers(Result<JsonValue, FirebaseError>);

    impl nsh_firebase_core::FirebaseHost for Answers {
        fn call(&self, _name: &str, _args: JsonValue) -> nsh_firebase_core::host::HostCallFuture {
            Box::pin(std::future::ready(self.0.clone()))
        }

        fn post(&self, name: &str, _args: JsonValue) -> Result<(), FirebaseError> {
            panic!("{name} must be a call with an answer");
        }
    }

    async fn recorded(
        answer: Result<JsonValue, FirebaseError>,
    ) -> (Result<(), FirebaseError>, usize, usize) {
        let transport = Arc::new(RecordingTransport::default());
        let perfmon = Perfmon::new(Arc::new(Answers(answer)), Some(transport.clone()));
        let result = perfmon
            .record_http_metric(event("e1", "api.test", 5.0))
            .await;
        (result, transport.sent().len(), perfmon.records().len())
    }

    #[tokio::test]
    async fn a_host_that_handles_no_metrics_falls_back_to_the_transport() {
        let unhandled = FirebaseError::new(HOST_ERROR, "the host handles no `x`");
        assert_eq!(recorded(Err(unhandled)).await, (Ok(()), 1, 1));
        assert_eq!(recorded(Ok(json!({}))).await, (Ok(()), 0, 1));
    }

    #[tokio::test]
    async fn a_native_failure_reaches_the_caller() {
        let failed = FirebaseError::new("perf/sdk-error", "no");
        assert_eq!(recorded(Err(failed.clone())).await, (Err(failed), 0, 0));
    }

    #[tokio::test]
    async fn a_start_without_a_string_id_is_a_host_error() {
        let perfmon = Perfmon::new(Arc::new(Answers(Ok(json!({ "id": 42 })))), None);
        let error = perfmon.start_trace("load").await.err().unwrap();
        assert_eq!(error.code, HOST_ERROR);
    }

    #[tokio::test]
    async fn collection_needs_the_native_tier() {
        let perfmon = Perfmon::new(Arc::new(nsh_firebase_core::PureHost), None);
        let refused = perfmon.set_performance_collection_enabled(true).await;
        assert_eq!(refused.unwrap_err().code, UNAVAILABLE);
        let screen = perfmon.start_screen_trace("home").await.err().unwrap();
        assert_eq!(screen.code, UNAVAILABLE);
    }
}
