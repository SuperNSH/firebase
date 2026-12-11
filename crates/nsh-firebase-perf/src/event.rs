use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkEvent {
    pub id: String,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub status: Option<i64>,
    pub started_at_ms: i64,
    pub duration_ms: f64,
    pub ttfb_ms: Option<f64>,
    pub request_bytes: Option<u64>,
    pub response_bytes: Option<u64>,
    pub error: Option<String>,
    pub initiator: Option<String>,
}

impl NetworkEvent {
    pub fn is_error(&self) -> bool {
        self.error.is_some()
            || self
                .status
                .is_some_and(|status| !(200..300).contains(&status))
    }
}

pub fn redact_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        let end = url.find(['?', '#']).unwrap_or(url.len());
        return url[..end].to_owned();
    };
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

pub fn split_host_path(url: &str) -> (String, String) {
    let rest = match url.split_once("://") {
        Some((_, after_scheme)) => after_scheme,
        None => return (String::new(), String::new()),
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, without_userinfo)| without_userinfo)
        .to_owned();
    let tail = &rest[authority_end..];
    let path = match tail.find(['?', '#']) {
        Some(at) if at > 0 => tail[..at].to_owned(),
        Some(_) => "/".to_owned(),
        None if tail.is_empty() => "/".to_owned(),
        None => tail.to_owned(),
    };
    (host, path)
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_event_id() -> String {
    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("evt-{}-{n}", nsh_core::time::unix_ms() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> NetworkEvent {
        NetworkEvent {
            id: "evt-1".to_owned(),
            method: "GET".to_owned(),
            url: "http://127.0.0.1:19000/todos.json".to_owned(),
            host: "127.0.0.1:19000".to_owned(),
            path: "/todos.json".to_owned(),
            status: Some(200),
            started_at_ms: 1_767_258_000_000,
            duration_ms: 120.0,
            ttfb_ms: Some(40.5),
            request_bytes: None,
            response_bytes: Some(24),
            error: None,
            initiator: Some("firebase-fetch".to_owned()),
        }
    }

    #[test]
    fn serde_uses_the_exact_prompt_json() {
        let event = sample();
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(
            value,
            json!({
                "id": "evt-1",
                "method": "GET",
                "url": "http://127.0.0.1:19000/todos.json",
                "host": "127.0.0.1:19000",
                "path": "/todos.json",
                "status": 200,
                "startedAtMs": 1_767_258_000_000_i64,
                "durationMs": 120.0,
                "ttfbMs": 40.5,
                "requestBytes": null,
                "responseBytes": 24,
                "error": null,
                "initiator": "firebase-fetch",
            })
        );
    }

    #[test]
    fn a_json_null_field_round_trips_as_none() {
        let text = r#"{"id":"e2","method":"POST","url":"https://api.test/a","host":"api.test",
            "path":"/a","status":null,"startedAtMs":42,"durationMs":12.5,"ttfbMs":null,
            "requestBytes":9,"responseBytes":null,"error":"boom","initiator":null}"#;
        let event: NetworkEvent = serde_json::from_str(text).unwrap();
        assert_eq!(event.status, None);
        assert_eq!(event.ttfb_ms, None);
        assert_eq!(event.error.as_deref(), Some("boom"));
        assert!(event.is_error());
        assert_eq!(event.duration_ms, 12.5);
    }

    #[test]
    fn an_http_error_status_is_an_error_without_an_error_field() {
        let mut event = sample();
        event.status = Some(503);
        assert!(event.is_error());
        event.status = Some(204);
        assert!(!event.is_error());
        event.status = None;
        event.error = None;
        assert!(!event.is_error());
        event.error = Some("offline".to_owned());
        assert!(event.is_error());
    }

    #[test]
    fn urls_split_into_host_and_path_like_the_typescript_side() {
        let cases = [
            ("http://api.test/a/b?x=1#frag", ("api.test", "/a/b")),
            ("https://api.test:8080", ("api.test:8080", "/")),
            (
                "http://user:pw@api.test/deep/path",
                ("api.test", "/deep/path"),
            ),
            ("http://api.test?x=1", ("api.test", "/")),
            ("not a url", ("", "")),
        ];
        for (url, want) in cases {
            assert_eq!(
                split_host_path(url),
                (want.0.to_owned(), want.1.to_owned()),
                "{url}"
            );
        }
    }

    #[test]
    fn ids_are_unique() {
        let a = next_event_id();
        let b = next_event_id();
        assert_ne!(a, b);
        assert!(a.starts_with("evt-"));
    }

    #[test]
    fn a_url_loses_its_credentials_query_and_fragment() {
        for (url, safe) in [
            ("https://a.test/v1/x?key=secret#frag", "https://a.test/v1/x"),
            ("https://user:pass@a.test:99/x", "https://a.test:99/x"),
            ("https://a.test?auth=secret", "https://a.test"),
            ("https://a.test/me@home?x", "https://a.test/me@home"),
            ("/relative?auth=secret", "/relative"),
        ] {
            assert_eq!(redact_url(url), safe);
        }
    }
}
