use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use nsh_core::platform::HttpRequest;
use nsh_firebase_core::{FirebaseError, error::NETWORK, join_url, send};

use crate::model::Batch;

pub trait Transport: Send + Sync {
    fn send<'a>(
        &'a self,
        batch: &'a Batch,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>>;
}

#[derive(Default)]
pub struct InMemoryTransport {
    batches: Mutex<Vec<Batch>>,
}

impl InMemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn batches(&self) -> Vec<Batch> {
        self.batches
            .lock()
            .expect("in-memory transport lock")
            .clone()
    }

    pub fn clear(&self) {
        self.batches
            .lock()
            .expect("in-memory transport lock")
            .clear();
    }
}

impl Transport for InMemoryTransport {
    fn send<'a>(
        &'a self,
        batch: &'a Batch,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        Box::pin(async move {
            self.batches
                .lock()
                .expect("in-memory transport lock")
                .push(batch.clone());
            Ok(())
        })
    }
}

pub struct CollectorTransport {
    endpoint: String,
}

impl CollectorTransport {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }
}

pub fn collector_request(endpoint: &str, batch: &Batch) -> HttpRequest {
    HttpRequest::post(
        join_url(endpoint, "collect"),
        batch.to_collector_lines().into_bytes(),
    )
    .header("Content-Type", "application/x-ndjson")
}

pub struct MeasurementProtocolTransport {
    base_url: String,
    api_secret: String,
    measurement_id: String,
}

impl MeasurementProtocolTransport {
    pub fn new(
        base_url: impl Into<String>,
        api_secret: impl Into<String>,
        measurement_id: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_secret: api_secret.into(),
            measurement_id: measurement_id.into(),
        }
    }
}

pub fn mp_collect_url(base_url: &str, api_secret: &str, measurement_id: &str) -> String {
    format!(
        "{}/mp/collect?api_secret={}&measurement_id={}",
        base_url.trim_end_matches('/'),
        percent_encode_query(api_secret),
        percent_encode_query(measurement_id)
    )
}

fn percent_encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn mp_collect_request(
    base_url: &str,
    api_secret: &str,
    measurement_id: &str,
    batch: &Batch,
) -> HttpRequest {
    HttpRequest::post(
        mp_collect_url(base_url, api_secret, measurement_id),
        batch.to_mp_body().to_string().into_bytes(),
    )
    .header("Content-Type", "application/json")
}

fn check_status(status: u16, what: &str) -> Result<(), FirebaseError> {
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(FirebaseError::new(
            NETWORK,
            format!("{what} responded with HTTP {status}"),
        ))
    }
}

impl Transport for CollectorTransport {
    fn send<'a>(
        &'a self,
        batch: &'a Batch,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        let request = collector_request(&self.endpoint, batch);
        Box::pin(async move {
            let response = send(request).await?;
            check_status(response.status(), "the collector")
        })
    }
}

impl Transport for MeasurementProtocolTransport {
    fn send<'a>(
        &'a self,
        batch: &'a Batch,
    ) -> Pin<Box<dyn Future<Output = Result<(), FirebaseError>> + 'a>> {
        let request = mp_collect_request(
            &self.base_url,
            &self.api_secret,
            &self.measurement_id,
            batch,
        );
        Box::pin(async move {
            let response = send(request).await?;
            check_status(response.status(), "the Measurement Protocol endpoint")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AnalyticsEvent;
    use serde_json::{Value as JsonValue, json};

    fn batch() -> Batch {
        Batch {
            client_id: "cid-1".to_owned(),
            user_id: Some("u-1".to_owned()),
            user_properties: json!({"difficulty": {"value": "hard"}}),
            non_personalized_ads: true,
            events: vec![AnalyticsEvent::new("level_up", json!({"level": 3}), 5_000)],
        }
    }

    #[test]
    fn the_collector_request_is_ndjson_to_collect() {
        let request = collector_request("http://127.0.0.1:18742/", &batch());
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "http://127.0.0.1:18742/collect");
        assert_eq!(
            request.headers,
            vec![("Content-Type".to_owned(), "application/x-ndjson".to_owned())]
        );
        let body = String::from_utf8(match request.body {
            nsh_core::platform::HttpBody::Bytes(bytes) => bytes,
            _ => panic!("the collector request carries bytes"),
        })
        .unwrap();
        assert!(body.contains("\"name\":\"level_up\""));
        assert!(body.contains("\"client_id\":\"cid-1\""));
        assert!(body.contains("\"user_id\":\"u-1\""));
    }

    #[test]
    fn the_mp_request_carries_the_secret_and_id_in_the_query() {
        let request = mp_collect_request(
            "https://www.google-analytics.com",
            "secret-1",
            "measure-1",
            &batch(),
        );
        assert_eq!(
            request.url,
            "https://www.google-analytics.com/mp/collect?api_secret=secret-1&measurement_id=measure-1"
        );
        assert_eq!(
            request.headers,
            vec![("Content-Type".to_owned(), "application/json".to_owned())]
        );
        let body = String::from_utf8(match request.body {
            nsh_core::platform::HttpBody::Bytes(bytes) => bytes,
            _ => panic!("the MP request carries bytes"),
        })
        .unwrap();
        let parsed: JsonValue = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["client_id"], "cid-1");
        assert_eq!(parsed["user_id"], "u-1");
        assert_eq!(parsed["non_personalized_ads"], true);
        assert_eq!(parsed["events"][0]["timestamp_micros"], 5_000_000);
    }

    #[test]
    fn mp_query_values_are_percent_encoded() {
        let url = mp_collect_url("https://www.google-analytics.com", "ab&c=x", "m=1");
        assert_eq!(
            url,
            "https://www.google-analytics.com/mp/collect?api_secret=ab%26c%3Dx&measurement_id=m%3D1"
        );
    }

    #[tokio::test]
    async fn the_in_memory_transport_records_batches() {
        let transport = InMemoryTransport::new();
        transport.send(&batch()).await.unwrap();
        transport.send(&batch()).await.unwrap();
        assert_eq!(transport.batches().len(), 2);
        transport.clear();
        assert!(transport.batches().is_empty());
    }
}
