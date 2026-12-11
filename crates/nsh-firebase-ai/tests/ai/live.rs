use std::{
    future::Future,
    sync::{Arc, Mutex},
};

use futures_util::{SinkExt, StreamExt};
use nsh_firebase_ai::{
    AI, AIError, FunctionResponse, GenerativeContentBlob, LiveGenerativeModel, LiveModelParams,
    LiveServerMessage, LiveSession, SessionResumptionConfig, get_live_generative_model,
};
use nsh_firebase_core::{
    FirebaseApp, delete_app,
    stream::{
        Connection, ConnectionDriver, PlatformTransport, ScriptedTransport, StreamEvent,
        StreamRequest, StreamTransport,
    },
};
use serde_json::{Value as JsonValue, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    WebSocketStream, accept_async,
    tungstenite::{
        Message,
        protocol::{CloseFrame, frame::coding::CloseCode},
    },
};

use crate::support::{ai_of, code_of, demo_app, list, name_of, read, vectors};

type Socket = WebSocketStream<TcpStream>;

const HOST: &str = "wss://firebasevertexai.googleapis.com";

struct LocalTransport {
    address: String,
    requests: Mutex<Vec<StreamRequest>>,
}

impl StreamTransport for LocalTransport {
    fn http(&self, request: StreamRequest) -> Connection {
        PlatformTransport.http(request)
    }

    fn socket(&self, mut request: StreamRequest) -> Connection {
        self.requests.lock().unwrap().push(request.clone());
        request.url = request.url.replacen(HOST, &self.address, 1);
        PlatformTransport.socket(request)
    }
}

async fn serve<F, R>(session: F) -> Arc<LocalTransport>
where
    F: Fn(Socket) -> R + Send + 'static,
    R: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let socket = accept_async(stream).await.unwrap();
            tokio::spawn(session(socket));
        }
    });
    Arc::new(LocalTransport {
        address,
        requests: Mutex::default(),
    })
}

async fn read_json(socket: &mut Socket) -> Option<JsonValue> {
    match socket.next().await {
        Some(Ok(Message::Text(text))) => Some(serde_json::from_str(&text).unwrap()),
        _ => None,
    }
}

async fn write_json(socket: &mut Socket, message: &JsonValue) {
    let text = Message::text(message.to_string());
    let _ = socket.send(text).await;
}

async fn greet(socket: &mut Socket) -> JsonValue {
    let setup = read_json(socket).await.unwrap();
    write_json(socket, &json!({ "setupComplete": {} })).await;
    setup
}

async fn hang_up(mut socket: Socket, code: u16) {
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: "bye".into(),
    };
    let _ = socket.close(Some(frame)).await;
    while let Some(Ok(_)) = socket.next().await {}
}

fn model_on(app: &Arc<FirebaseApp>, transport: Arc<dyn StreamTransport>) -> LiveGenerativeModel {
    let params = LiveModelParams {
        model: "gemini-x".to_owned(),
        ..LiveModelParams::default()
    };
    let ai = AI::google_ai(app).with_transport(transport);
    get_live_generative_model(&ai, params).unwrap()
}

async fn received(session: &LiveSession) -> (Vec<LiveServerMessage>, Option<String>) {
    let mut messages = Vec::new();
    while let Some(message) = session.receive().await {
        match message {
            Ok(message) => messages.push(message),
            Err(error) => return (messages, Some(error.code)),
        }
    }
    (messages, None)
}

fn typed(kind: &str, fields: JsonValue) -> JsonValue {
    let mut typed = fields;
    typed["type"] = json!(kind);
    typed
}

fn json_of(message: &LiveServerMessage) -> JsonValue {
    match message {
        LiveServerMessage::ServerContent(content) => typed("serverContent", json!(content)),
        LiveServerMessage::ToolCall { function_calls } => {
            typed("toolCall", json!({ "functionCalls": function_calls }))
        }
        LiveServerMessage::ToolCallCancellation { function_ids } => typed(
            "toolCallCancellation",
            json!({ "functionIds": function_ids }),
        ),
        LiveServerMessage::GoingAwayNotice { time_left } => {
            typed("goingAwayNotice", json!({ "timeLeft": time_left }))
        }
        LiveServerMessage::SessionResumptionUpdate(update) => {
            typed("sessionResumptionUpdate", json!(update))
        }
    }
}

#[tokio::test]
async fn every_session_opens_with_its_setup() {
    for vector in list(&vectors("live")["setups"]) {
        let (sender, mut setups) = tokio::sync::mpsc::unbounded_channel();
        let transport = serve(move |mut socket| {
            let sender = sender.clone();
            async move {
                sender.send(greet(&mut socket).await).unwrap();
                read_json(&mut socket).await;
            }
        })
        .await;
        let ai = ai_of(vector).with_transport(transport.clone());
        let model = get_live_generative_model(&ai, read(&vector["params"])).unwrap();
        let resumption: Option<SessionResumptionConfig> = vector.get("resumption").map(read);
        let session = model.connect(resumption).await.unwrap();
        assert!(!session.is_closed());
        let name = name_of(vector);
        let setup = setups.recv().await.unwrap();
        assert_eq!(setup, json!({ "setup": vector["setup"] }), "{name}");
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests[0].url, vector["url"].as_str().unwrap(), "{name}");
        let mut headers = requests[0].headers.iter();
        assert!(
            headers.any(|(header, _)| header == "X-Goog-Api-Client"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_servers_messages_arrive_in_order_until_it_hangs_up() {
    let transport = serve(|mut socket| async move {
        greet(&mut socket).await;
        let messages = vectors("live")["messages"].clone();
        for vector in list(&messages) {
            write_json(&mut socket, &vector["server"]).await;
        }
        let first = messages[0]["server"].to_string().into_bytes();
        socket.send(Message::binary(first)).await.unwrap();
        hang_up(socket, 1000).await;
    })
    .await;
    let session = model_on(&demo_app(), transport)
        .connect(None)
        .await
        .unwrap();
    let (messages, code) = received(&session).await;
    let vectors = vectors("live");
    let known = list(&vectors["messages"])
        .iter()
        .map(|vector| vector["message"].clone())
        .filter(|message| !message.is_null());
    let mut expected: Vec<JsonValue> = known.collect();
    expected.push(expected[0].clone());
    let messages: Vec<JsonValue> = messages.iter().map(json_of).collect();
    assert_eq!(messages, expected);
    assert_eq!(code, None);
    assert!(session.is_closed());
}

#[tokio::test]
async fn what_the_app_sends_goes_out_as_it_should() {
    let (sender, mut sent) = tokio::sync::mpsc::unbounded_channel();
    let transport = serve(move |mut socket| {
        let sender = sender.clone();
        async move {
            greet(&mut socket).await;
            while let Some(message) = read_json(&mut socket).await {
                sender.send(message).unwrap();
            }
        }
    })
    .await;
    let session = model_on(&demo_app(), transport)
        .connect(None)
        .await
        .unwrap();
    let response = FunctionResponse {
        id: Some("1".to_owned()),
        name: "f".to_owned(),
        response: read(&json!({ "ok": true })),
        parts: None,
    };
    session.send("hi", false).unwrap();
    session.send_text_realtime("t").unwrap();
    let audio = GenerativeContentBlob::new("audio/pcm", "AA==");
    session.send_audio_realtime(&audio).unwrap();
    let video = GenerativeContentBlob::new("image/jpeg", "AA==");
    session.send_video_realtime(&video).unwrap();
    session.send_start_activity_realtime().unwrap();
    session.send_stop_activity_realtime().unwrap();
    session.send_function_responses(&[response]).unwrap();
    for expected in list(&vectors("live")["sent"]) {
        assert_eq!(sent.recv().await.as_ref(), Some(expected));
    }
}

#[tokio::test]
async fn a_session_that_ends_says_why() {
    let end_by = |end: &'static str| async move {
        let transport = serve(move |mut socket| async move {
            greet(&mut socket).await;
            match end {
                "failure" => hang_up(socket, 1011).await,
                "reset" => drop(socket),
                "nonsense" => {
                    socket.send(Message::text("{oops")).await.unwrap();
                    read_json(&mut socket).await;
                }
                "error" => {
                    let error = json!({ "error": { "message": "late" } });
                    write_json(&mut socket, &error).await;
                    read_json(&mut socket).await;
                }
                _ => hang_up(socket, 1000).await,
            }
        })
        .await;
        let session = model_on(&demo_app(), transport)
            .connect(None)
            .await
            .unwrap();
        (received(&session).await.1, session)
    };
    for (end, code) in [
        ("failure", "ai/session-closed"),
        ("reset", "ai/fetch-error"),
        ("nonsense", "ai/parse-failed"),
        ("error", "ai/fetch-error"),
    ] {
        assert_eq!(end_by(end).await.0.as_deref(), Some(code), "{end}");
    }
    let (code, session) = end_by("goodbye").await;
    assert_eq!(code, None);
    let late = code_of(session.send("late", true));
    assert_eq!(late.as_deref(), Some("ai/request-error"));
    let after = received(&session).await.1;
    assert_eq!(after.as_deref(), Some("ai/session-closed"));
}

async fn quiet_server() -> Arc<LocalTransport> {
    serve(|mut socket| async move {
        greet(&mut socket).await;
        while read_json(&mut socket).await.is_some() {}
    })
    .await
}

#[tokio::test]
async fn closing_a_session_or_deleting_its_app_ends_it() {
    let transport = quiet_server().await;
    let app = demo_app();
    let model = model_on(&app, transport);
    let session = model.connect(None).await.unwrap();
    let closing = async {
        tokio::task::yield_now().await;
        session.close();
        session.close();
    };
    let (pending, second, ()) = tokio::join!(session.receive(), session.receive(), closing);
    assert_eq!((pending, second), (None, None));
    assert!(session.is_closed());
    let other = model.connect(None).await.unwrap();
    delete_app(&app);
    assert!(other.is_closed());
}

#[tokio::test]
async fn a_session_resumes_on_a_new_socket() {
    let (sender, mut setups) = tokio::sync::mpsc::unbounded_channel();
    let transport = serve(move |mut socket| {
        let sender = sender.clone();
        async move {
            let mut setup = greet(&mut socket).await;
            let resumption = setup["setup"]["sessionResumption"].take();
            let resumed = resumption["handle"].is_string();
            sender.send(resumption).unwrap();
            if resumed {
                let turn = json!({ "serverContent": { "turnComplete": true } });
                write_json(&mut socket, &turn).await;
                hang_up(socket, 1000).await;
            } else {
                read_json(&mut socket).await;
            }
        }
    })
    .await;
    let model = model_on(&demo_app(), transport);
    let fixed = model.connect(None).await.unwrap();
    let refused = code_of(fixed.resume_session(None).await);
    assert_eq!(refused.as_deref(), Some("ai/unsupported"));
    let session = model
        .connect(Some(SessionResumptionConfig::default()))
        .await
        .unwrap();
    let resumption = SessionResumptionConfig {
        handle: Some("h".to_owned()),
    };
    let (pending, resumed) =
        tokio::join!(session.receive(), session.resume_session(Some(resumption)));
    assert_eq!(pending, None);
    resumed.unwrap();
    let (messages, code) = received(&session).await;
    let messages: Vec<JsonValue> = messages.iter().map(json_of).collect();
    assert_eq!(
        messages,
        [json!({ "type": "serverContent", "turnComplete": true })]
    );
    assert_eq!(code, None);
    for expected in [JsonValue::Null, json!({}), json!({ "handle": "h" })] {
        assert_eq!(setups.recv().await, Some(expected));
    }
}

async fn refused_by(script: impl Fn(&ConnectionDriver)) -> Option<String> {
    let transport = Arc::new(ScriptedTransport::new());
    let model = model_on(&demo_app(), transport.clone());
    let server = async {
        let mut opened = loop {
            match transport.take() {
                Some(opened) => break opened,
                None => tokio::task::yield_now().await,
            }
        };
        assert!(opened.is_socket);
        script(&opened.driver);
        opened.driver.next_message().await;
        std::future::pending::<()>().await;
    };
    let connecting = async { code_of(model.connect(None).await) };
    tokio::select! {
        code = connecting => code,
        () = server => None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_setup_the_server_does_not_complete_fails() {
    let opened = StreamEvent::Opened { status: 101 };
    let text = |message: JsonValue| StreamEvent::Text(message.to_string());
    let closed = StreamEvent::Closed {
        code: 1008,
        reason: "policy".to_owned(),
    };
    for (events, code) in [
        (
            vec![text(json!({ "serverContent": {} }))],
            "ai/response-error",
        ),
        (
            vec![text(json!({ "error": { "message": "no" } }))],
            "ai/fetch-error",
        ),
        (vec![closed], "ai/session-closed"),
        (Vec::new(), "core/timeout"),
    ] {
        let refused = refused_by(|driver| {
            driver.emit(opened.clone());
            for event in events.clone() {
                driver.emit(event);
            }
        });
        assert_eq!(refused.await.as_deref(), Some(code));
    }
}

#[tokio::test]
async fn a_setup_without_a_network_fails() {
    let offline = refused_by(|driver| driver.fail("core/network", "refused"));
    assert_eq!(offline.await.as_deref(), Some("core/network"));
}

#[tokio::test]
async fn a_socket_that_cannot_open_fails() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    let transport = Arc::new(LocalTransport {
        address,
        requests: Mutex::default(),
    });
    let opened: Result<LiveSession, AIError> = model_on(&demo_app(), transport).connect(None).await;
    assert_eq!(code_of(opened).as_deref(), Some("core/network"));
}
