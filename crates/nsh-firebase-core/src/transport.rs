use std::time::Duration;

use nsh_core::{
    element::HttpResponse, platform::HttpRequest, prelude::fetch, websocket::WebSocketRequest,
};

use crate::{error::FirebaseError, wire::within};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

pub fn join_url(base: &str, path: &str) -> String {
    let trim_base = base.trim_end_matches('/');
    let path = path.trim_start_matches('/');
    format!("{trim_base}/{path}")
}

pub async fn send(request: HttpRequest) -> Result<HttpResponse, FirebaseError> {
    send_within(request, DEFAULT_TIMEOUT).await
}

pub async fn send_within(
    request: HttpRequest,
    timeout: Duration,
) -> Result<HttpResponse, FirebaseError> {
    within("the request", timeout, async {
        fetch(request)
            .await
            .map_err(|message| FirebaseError::from_transport_message(&message))
    })
    .await
}

pub fn socket_request(
    url: &str,
    protocols: Vec<String>,
    headers: Vec<(String, String)>,
) -> WebSocketRequest {
    WebSocketRequest {
        url: url.to_owned(),
        protocols,
        headers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_url_uses_one_slash_whatever_the_sides_have() {
        assert_eq!(
            join_url("http://127.0.0.1:19000", "/todos.json"),
            "http://127.0.0.1:19000/todos.json"
        );
        assert_eq!(
            join_url("http://127.0.0.1:19000/", "todos.json"),
            "http://127.0.0.1:19000/todos.json"
        );
        assert_eq!(
            join_url("http://127.0.0.1:19000", "a/b.json"),
            "http://127.0.0.1:19000/a/b.json"
        );
    }

    #[test]
    fn socket_requests_normalize_the_url() {
        let request = socket_request("wss://example.test/ws", vec!["v1".to_owned()], vec![]);
        assert_eq!(request.url, "wss://example.test/ws");
        assert_eq!(request.protocols, vec!["v1".to_owned()]);
    }
}
