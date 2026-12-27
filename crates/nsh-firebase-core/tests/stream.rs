use futures_util::{SinkExt, StreamExt};
use nsh_firebase_core::stream::{
    Connection, PlatformTransport, SocketMessage, StreamEvent, StreamRequest, StreamTransport,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};
use tokio_tungstenite::{
    accept_async,
    tungstenite::{
        Message,
        protocol::{CloseFrame, frame::coding::CloseCode},
    },
};

async fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn next(connection: &mut Connection) -> StreamEvent {
    tokio::time::timeout(std::time::Duration::from_secs(20), connection.next())
        .await
        .expect("an event in time")
        .expect("the stream goes on")
}

async fn read_head(stream: &mut tokio::net::TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(head).unwrap()
}

#[tokio::test]
async fn a_response_arrives_chunk_by_chunk_before_it_ends() {
    let (listener, port) = listener().await;
    let (resume, resumed) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let head = read_head(&mut stream).await;
        let start = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\none\r\n";
        stream.write_all(start.as_bytes()).await.unwrap();
        resumed.await.unwrap();
        stream.write_all(b"3\r\ntwo\r\n0\r\n\r\n").await.unwrap();
        head
    });
    let request = StreamRequest::new("GET", &format!("http://127.0.0.1:{port}/listen"))
        .header("Accept", "text/event-stream");
    let mut connection = PlatformTransport.http(request);
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Opened { status: 200 }
    );
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Chunk(b"one".to_vec())
    );
    resume.send(()).unwrap();
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Chunk(b"two".to_vec())
    );
    assert!(matches!(
        next(&mut connection).await,
        StreamEvent::Closed { .. }
    ));
    assert_eq!(connection.next().await, None);
    let head = server.await.unwrap().to_ascii_lowercase();
    assert!(head.starts_with("get /listen http/1.1"));
    assert!(head.contains("accept: text/event-stream"));
}

#[tokio::test]
async fn a_silent_response_fails_after_the_requests_own_idle_timeout() {
    let (listener, port) = listener().await;
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        read_head(&mut stream).await;
        let start = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\none\r\n";
        stream.write_all(start.as_bytes()).await.unwrap();
        std::future::pending::<()>().await;
    });
    let request = StreamRequest::new("GET", &format!("http://127.0.0.1:{port}/slow"))
        .idle_timeout(std::time::Duration::from_millis(300));
    let mut connection = PlatformTransport.http(request);
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Opened { status: 200 }
    );
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Chunk(b"one".to_vec())
    );
    let StreamEvent::Failed(error) = next(&mut connection).await else {
        panic!("the silent stream went on");
    };
    assert_eq!(error.code, "core/timeout");
    server.abort();
}

#[tokio::test]
async fn an_http_error_status_is_an_answer() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        read_head(&mut stream).await;
        let reply = b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(reply).await.unwrap();
        stream.shutdown().await.unwrap();
    });
    let mut connection = PlatformTransport.http(StreamRequest::new(
        "GET",
        &format!("http://127.0.0.1:{port}/"),
    ));
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Opened { status: 503 }
    );
}

#[tokio::test]
async fn a_refused_connection_fails_once_without_its_query() {
    let (listener, port) = listener().await;
    drop(listener);
    let url = format!("http://127.0.0.1:{port}/x?auth=secret-token");
    let mut connection = PlatformTransport.http(StreamRequest::new("GET", &url));
    let StreamEvent::Failed(error) = next(&mut connection).await else {
        panic!("the stream opened");
    };
    assert_eq!(error.code, "core/network");
    assert!(!error.to_string().contains("secret-token"));
    assert_eq!(connection.next().await, None);
}

#[tokio::test]
async fn a_socket_talks_both_ways_and_reports_its_close() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        let heard = socket.next().await.unwrap().unwrap();
        socket.send(heard).await.unwrap();
        let close = CloseFrame {
            code: CloseCode::Library(4001),
            reason: "done".into(),
        };
        socket.send(Message::Close(Some(close))).await.unwrap();
        let _ = socket.next().await;
    });
    let request = StreamRequest::new("GET", &format!("ws://127.0.0.1:{port}/ws"));
    let mut connection = PlatformTransport.socket(request);
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Opened { status: 101 }
    );
    assert!(connection.send(SocketMessage::Text("hello".to_owned())));
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Text("hello".to_owned())
    );
    assert_eq!(
        next(&mut connection).await,
        StreamEvent::Closed {
            code: 4001,
            reason: "done".to_owned()
        }
    );
}

#[tokio::test]
async fn dropping_a_socket_closes_it() {
    let (listener, port) = listener().await;
    let (closed, close) = oneshot::channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
        closed.send(()).unwrap();
    });
    let request = StreamRequest::new("GET", &format!("ws://127.0.0.1:{port}/ws"));
    let mut connection = PlatformTransport.socket(request);
    next(&mut connection).await;
    drop(connection);
    tokio::time::timeout(std::time::Duration::from_secs(20), close)
        .await
        .expect("the server sees the close")
        .unwrap();
}
