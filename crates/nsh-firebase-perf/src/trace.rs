use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use nsh_firebase_core::{
    FirebaseError, lock,
    wire_gen::{
        PerfStartScreenTrace, PerfStartScreenTraceArgs, PerfStartTrace, PerfStartTraceArgs,
        PerfStopScreenTrace, PerfStopScreenTraceArgs, PerfStopTrace, PerfStopTraceArgs,
    },
};

use crate::{
    attributes::Attributes,
    perf::{PerfRecord, Perfmon, TraceRecord},
    run::Run,
};

pub struct Trace {
    perfmon: Arc<Perfmon>,
    name: String,
    run: Run,
    metrics: Mutex<BTreeMap<String, f64>>,
    attributes: Attributes,
    record: Mutex<Option<TraceRecord>>,
}

impl Trace {
    pub(crate) fn new(perfmon: Arc<Perfmon>, name: &str) -> Arc<Self> {
        Arc::new(Self {
            perfmon,
            name: name.to_owned(),
            run: Run::default(),
            metrics: Mutex::default(),
            attributes: Attributes::default(),
            record: Mutex::default(),
        })
    }

    pub async fn start(&self) -> Result<(), FirebaseError> {
        let Some(begun) = self.run.begin() else {
            return Ok(());
        };
        let args = PerfStartTraceArgs {
            name: self.name.clone(),
        };
        let reply = self.perfmon.native::<PerfStartTrace>(&args).await;
        self.run
            .started(begun, reply.map(|reply| reply.map(|reply| reply.id)))
    }

    pub fn put_metric(&self, name: impl Into<String>, value: f64) {
        lock(&self.metrics).insert(name.into(), value);
    }

    pub fn increment_metric(&self, name: impl Into<String>, by: f64) {
        *lock(&self.metrics).entry(name.into()).or_default() += by;
    }

    pub fn get_metric(&self, name: &str) -> f64 {
        lock(&self.metrics).get(name).copied().unwrap_or_default()
    }

    pub fn get_metrics(&self) -> BTreeMap<String, f64> {
        lock(&self.metrics).clone()
    }

    pub fn remove_metric(&self, name: &str) {
        lock(&self.metrics).remove(name);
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

    pub async fn stop(self: Arc<Self>) -> Result<TraceRecord, FirebaseError> {
        let Some(ended) = self.run.end()? else {
            return Ok(lock(&self.record).clone().unwrap_or_else(|| self.empty()));
        };
        let record = TraceRecord {
            started_at_ms: ended.started_at_ms,
            duration_ms: ended.duration_ms,
            metrics: self.get_metrics(),
            attributes: self.get_attributes(),
            ..self.empty()
        };
        *lock(&self.record) = Some(record.clone());
        let kept = PerfRecord::Trace(record.clone());
        let Some(id) = ended.native_id else {
            self.perfmon.deliver(kept).await?;
            return Ok(record);
        };
        self.perfmon.keep(kept);
        let metrics: BTreeMap<String, i64> = record
            .metrics
            .iter()
            .map(|(name, value)| (name.clone(), *value as i64))
            .collect();
        let args = PerfStopTraceArgs {
            id,
            metrics: (!metrics.is_empty()).then_some(metrics),
            attributes: (!record.attributes.is_empty()).then(|| record.attributes.clone()),
        };
        self.perfmon.required::<PerfStopTrace>(&args).await?;
        Ok(record)
    }

    fn empty(&self) -> TraceRecord {
        TraceRecord {
            name: self.name.clone(),
            started_at_ms: 0,
            duration_ms: 0.0,
            metrics: BTreeMap::new(),
            attributes: BTreeMap::new(),
        }
    }
}

pub struct ScreenTrace {
    perfmon: Arc<Perfmon>,
    name: String,
    run: Run,
}

impl ScreenTrace {
    pub(crate) fn new(perfmon: Arc<Perfmon>, name: &str) -> Arc<Self> {
        Arc::new(Self {
            perfmon,
            name: name.to_owned(),
            run: Run::default(),
        })
    }

    pub async fn start(&self) -> Result<(), FirebaseError> {
        let Some(begun) = self.run.begin() else {
            return Ok(());
        };
        let args = PerfStartScreenTraceArgs {
            name: self.name.clone(),
        };
        let reply = self.perfmon.required::<PerfStartScreenTrace>(&args).await;
        self.run.started(begun, reply.map(|reply| Some(reply.id)))
    }

    pub async fn stop(&self) -> Result<(), FirebaseError> {
        let Some(id) = self.run.end()?.and_then(|ended| ended.native_id) else {
            return Ok(());
        };
        self.perfmon
            .required::<PerfStopScreenTrace>(&PerfStopScreenTraceArgs { id })
            .await
            .map(drop)
    }
}
