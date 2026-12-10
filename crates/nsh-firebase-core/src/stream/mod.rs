mod scripted;
#[cfg(not(target_arch = "wasm32"))]
mod tls;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
mod worker;

use std::future::Future;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::error::FirebaseError;

pub use self::scripted::{Opened, ScriptedTransport};

#[derive(Clone, PartialEq, Eq)]
pub struct StreamRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl StreamRequest {
    pub fn new(method: &str, url: &str) -> Self {
        Self {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }
}

impl std::fmt::Debug for StreamRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamRequest")
            .field("method", &self.method)
            .field("url", &crate::redact::redact(&self.url))
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Opened { status: u16 },
    Chunk(Vec<u8>),
    Text(String),
    Binary(Vec<u8>),
    Closed { code: u16, reason: String },
    Failed(FirebaseError),
}

impl StreamEvent {
    fn is_last(&self) -> bool {
        matches!(self, Self::Closed { .. } | Self::Failed(_))
    }
}

impl std::fmt::Debug for StreamEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened { status } => write!(f, "Opened({status})"),
            Self::Chunk(bytes) => write!(f, "Chunk({} bytes)", bytes.len()),
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Self::Binary(bytes) => write!(f, "Binary({} bytes)", bytes.len()),
            Self::Closed { code, .. } => write!(f, "Closed({code})"),
            Self::Failed(error) => write!(f, "Failed({})", error.code),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum SocketMessage {
    Text(String),
    Binary(Vec<u8>),
}

pub struct Connection {
    events: UnboundedReceiver<StreamEvent>,
    messages: UnboundedSender<SocketMessage>,
    ended: bool,
}

impl Connection {
    pub fn pair() -> (Self, ConnectionDriver) {
        let (events, received) = unbounded_channel();
        let (messages, outgoing) = unbounded_channel();
        let connection = Self {
            events: received,
            messages,
            ended: false,
        };
        (connection, ConnectionDriver { events, outgoing })
    }

    pub async fn next(&mut self) -> Option<StreamEvent> {
        if self.ended {
            return None;
        }
        let event = self.events.recv().await.unwrap_or_else(|| {
            StreamEvent::Failed(FirebaseError::new(
                crate::error::NETWORK,
                "the stream stopped",
            ))
        });
        self.ended = event.is_last();
        Some(event)
    }

    pub fn send(&self, message: SocketMessage) -> bool {
        !self.ended && self.messages.send(message).is_ok()
    }
}

pub struct ConnectionDriver {
    events: UnboundedSender<StreamEvent>,
    outgoing: UnboundedReceiver<SocketMessage>,
}

impl ConnectionDriver {
    pub fn emit(&self, event: StreamEvent) -> bool {
        self.events.send(event).is_ok()
    }

    pub fn fail(&self, code: &str, message: impl Into<String>) {
        self.emit(StreamEvent::Failed(FirebaseError::new(code, message)));
    }

    pub fn next_message(&mut self) -> impl Future<Output = Option<SocketMessage>> + '_ {
        self.outgoing.recv()
    }

    pub fn is_dropped(&self) -> bool {
        self.events.is_closed()
    }
}

pub trait StreamTransport: Send + Sync {
    fn http(&self, request: StreamRequest) -> Connection;
    fn socket(&self, request: StreamRequest) -> Connection;
}

pub struct PlatformTransport;

impl StreamTransport for PlatformTransport {
    fn http(&self, request: StreamRequest) -> Connection {
        let (connection, driver) = Connection::pair();
        #[cfg(not(target_arch = "wasm32"))]
        worker::http(request, driver);
        #[cfg(target_arch = "wasm32")]
        web::http(request, driver);
        connection
    }

    fn socket(&self, request: StreamRequest) -> Connection {
        let (connection, driver) = Connection::pair();
        #[cfg(not(target_arch = "wasm32"))]
        worker::socket(request, driver);
        #[cfg(target_arch = "wasm32")]
        web::socket(request, driver);
        connection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_connection_ends_after_its_last_event() {
        let (mut connection, driver) = Connection::pair();
        driver.emit(StreamEvent::Closed {
            code: 1000,
            reason: String::new(),
        });
        driver.emit(StreamEvent::Chunk(vec![1]));
        assert!(matches!(
            connection.next().await,
            Some(StreamEvent::Closed { .. })
        ));
        assert_eq!(connection.next().await, None);
        assert!(!connection.send(SocketMessage::Text("late".to_owned())));
    }

    #[tokio::test]
    async fn a_driver_that_vanishes_fails_the_connection_once() {
        let (mut connection, driver) = Connection::pair();
        drop(driver);
        assert!(matches!(
            connection.next().await,
            Some(StreamEvent::Failed(_))
        ));
        assert_eq!(connection.next().await, None);
    }

    #[test]
    fn debug_output_never_holds_a_payload_or_a_query() {
        let event = StreamEvent::Text("secret".to_owned());
        assert!(!format!("{event:?}").contains("secret"));
        let request = StreamRequest::new("GET", "https://a.test/x?auth=secret");
        assert!(!format!("{request:?}").contains("secret"));
    }
}
