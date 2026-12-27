use std::{io::Read, sync::OnceLock, thread, time::Duration};

use futures_util::{SinkExt, StreamExt};
use tokio::runtime::{Builder, Handle};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderName, HeaderValue, Request},
    },
};
use ureq::tls::{RootCerts, TlsConfig};

use super::{ConnectionDriver, SocketMessage, StreamEvent, StreamRequest, tls};
use crate::{
    error::{FirebaseError, INVALID_ARGUMENT, NETWORK, TIMEOUT, UNAVAILABLE},
    redact::redact,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(75);
const CHUNK_BYTES: usize = 16 * 1024;
const NORMAL_CLOSURE: u16 = 1000;
const NO_STATUS: u16 = 1005;

fn runtime() -> Option<&'static Handle> {
    static HANDLE: OnceLock<Option<Handle>> = OnceLock::new();
    HANDLE
        .get_or_init(|| {
            let runtime = Builder::new_current_thread().enable_all().build().ok()?;
            let handle = runtime.handle().clone();
            thread::Builder::new()
                .name("nsh-firebase-stream".to_owned())
                .spawn(move || runtime.block_on(std::future::pending::<()>()))
                .ok()?;
            Some(handle)
        })
        .as_ref()
}

pub(super) fn http(request: StreamRequest, driver: ConnectionDriver) {
    match runtime() {
        Some(runtime) => {
            runtime.spawn_blocking(move || {
                if let Err(error) = read_http(request, &driver) {
                    driver.emit(StreamEvent::Failed(error));
                }
            });
        }
        None => driver.fail(UNAVAILABLE, "no thread could start for the stream"),
    }
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let roots = if cfg!(target_os = "android") {
            RootCerts::WebPki
        } else {
            RootCerts::PlatformVerifier
        };
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(IDLE_TIMEOUT))
            .tls_config(
                TlsConfig::builder()
                    .root_certs(roots)
                    .unversioned_rustls_crypto_provider(tls::provider())
                    .build(),
            )
            .build()
            .into()
    })
}

fn read_http(request: StreamRequest, driver: &ConnectionDriver) -> Result<(), FirebaseError> {
    let mut builder = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(request.url.as_str());
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let idle = Some(request.idle_timeout.unwrap_or(IDLE_TIMEOUT));
    let response = if request.body.is_empty() {
        let request = builder.body(()).map_err(invalid_request)?;
        agent().run(
            agent()
                .configure_request(request)
                .timeout_per_read(idle)
                .build(),
        )
    } else {
        let request = builder.body(request.body).map_err(invalid_request)?;
        agent().run(
            agent()
                .configure_request(request)
                .timeout_per_read(idle)
                .build(),
        )
    }
    .map_err(|error| stream_error(&error))?;
    driver.emit(StreamEvent::Opened {
        status: response.status().as_u16(),
    });
    let mut reader = response.into_body().into_reader();
    let mut buffer = vec![0; CHUNK_BYTES];
    while !driver.is_dropped() {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| stream_error(&ureq::Error::from(error)))?;
        if read == 0 {
            driver.emit(StreamEvent::Closed {
                code: NORMAL_CLOSURE,
                reason: String::new(),
            });
            return Ok(());
        }
        driver.emit(StreamEvent::Chunk(buffer[..read].to_vec()));
    }
    Ok(())
}

fn stream_error(error: &ureq::Error) -> FirebaseError {
    let code = match error {
        ureq::Error::Timeout(_) => TIMEOUT,
        ureq::Error::BadUri(_) => INVALID_ARGUMENT,
        _ => NETWORK,
    };
    FirebaseError::new(code, format!("the stream failed: {error}"))
}

fn invalid_request(error: impl std::fmt::Display) -> FirebaseError {
    FirebaseError::new(
        INVALID_ARGUMENT,
        format!("the stream request is not valid: {error}"),
    )
}

pub(super) fn socket(request: StreamRequest, mut driver: ConnectionDriver) {
    match runtime() {
        Some(runtime) => {
            runtime.spawn(async move {
                if let Err(error) = run_socket(request, &mut driver).await {
                    driver.emit(StreamEvent::Failed(error));
                }
            });
        }
        None => driver.fail(UNAVAILABLE, "no thread could start for the socket"),
    }
}

fn handshake(request: &StreamRequest) -> Result<Request<()>, FirebaseError> {
    let mut handshake = request
        .url
        .as_str()
        .into_client_request()
        .map_err(invalid_request)?;
    for (name, value) in &request.headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(invalid_request)?;
        let value = HeaderValue::from_str(value).map_err(invalid_request)?;
        handshake.headers_mut().insert(name, value);
    }
    Ok(handshake)
}

async fn run_socket(
    request: StreamRequest,
    driver: &mut ConnectionDriver,
) -> Result<(), FirebaseError> {
    let config = tls::client_config()
        .map_err(|error| FirebaseError::new(NETWORK, format!("no TLS: {error}")))?;
    let connecting = connect_async_tls_with_config(
        handshake(&request)?,
        None,
        true,
        Some(Connector::Rustls(config)),
    );
    let (mut socket, response) = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
        .await
        .map_err(|_| FirebaseError::new(TIMEOUT, "the socket did not connect in time"))?
        .map_err(|error| FirebaseError::new(NETWORK, format!("the socket failed: {error}")))?;
    driver.emit(StreamEvent::Opened {
        status: response.status().as_u16(),
    });
    loop {
        tokio::select! {
            received = socket.next() => match received {
                Some(Ok(Message::Text(text))) => {
                    driver.emit(StreamEvent::Text(text.to_string()));
                }
                Some(Ok(Message::Binary(bytes))) => {
                    driver.emit(StreamEvent::Binary(bytes.to_vec()));
                }
                Some(Ok(Message::Close(frame))) => {
                    let (code, reason) = frame.map_or((NO_STATUS, String::new()), |frame| {
                        (frame.code.into(), redact(frame.reason.as_str()))
                    });
                    driver.emit(StreamEvent::Closed { code, reason });
                    return Ok(());
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    return Err(FirebaseError::new(NETWORK, format!("the socket failed: {error}")));
                }
                None => {
                    driver.emit(StreamEvent::Closed { code: NO_STATUS, reason: String::new() });
                    return Ok(());
                }
            },
            message = driver.next_message() => {
                let message = match message {
                    Some(SocketMessage::Text(text)) => Message::text(text),
                    Some(SocketMessage::Binary(bytes)) => Message::binary(bytes),
                    None => {
                        let _ = socket.close(None).await;
                        return Ok(());
                    }
                };
                socket.send(message).await.map_err(|error| {
                    FirebaseError::new(NETWORK, format!("the socket failed: {error}"))
                })?;
            }
        }
    }
}
