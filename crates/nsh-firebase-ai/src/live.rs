use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    task::{Context, Poll},
    time::Duration,
};

use nsh_firebase_core::{
    Subscription, join_url,
    logging::{LogLevel, log},
    stream::{Connection, SocketMessage, StreamEvent, StreamRequest},
    wire_gen::codes::ai as codes,
};
use serde_json::{Value as JsonValue, json};
use tokio::sync::{Mutex, Notify};

use crate::{
    ai::AI,
    content::{
        Content, FunctionCall, FunctionResponse, GenerativeContentBlob, MessageInput,
        format_new_content,
    },
    error::AIError,
    model::{as_system, model_name, to_json, write_top_k},
    requests::{LiveModelParams, RealtimeInputConfig, SessionResumptionConfig},
    transport::{bounded, identity_headers, parse_message, read_message, service_url},
};

const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
const NORMAL_CLOSES: [u16; 3] = [1000, 1001, 1005];

record! {
    Transcription {
        text: String,
        finished: bool,
    }
    LiveServerContent {
        model_turn: Content,
        turn_complete: bool,
        interrupted: bool,
        input_transcription: Transcription,
        output_transcription: Transcription,
    }
    LiveSessionResumptionUpdate {
        new_handle: String,
        resumable: bool,
        last_consumed_client_message_index: i64,
    }
    WireToolCall {
        function_calls: Vec<FunctionCall>,
    }
    WireToolCallCancellation {
        ids: Vec<String>,
    }
    WireGoAway {
        time_left: String,
    }
    WireServerMessage {
        server_content: LiveServerContent,
        tool_call: WireToolCall,
        tool_call_cancellation: WireToolCallCancellation,
        go_away: WireGoAway,
        session_resumption_update: LiveSessionResumptionUpdate,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveServerMessage {
    ServerContent(Box<LiveServerContent>),
    ToolCall { function_calls: Vec<FunctionCall> },
    ToolCallCancellation { function_ids: Vec<String> },
    GoingAwayNotice { time_left: f64 },
    SessionResumptionUpdate(LiveSessionResumptionUpdate),
}

fn seconds_of(duration: Option<&str>) -> f64 {
    duration
        .and_then(|duration| duration.strip_suffix('s')?.parse().ok())
        .unwrap_or(0.0)
}

fn live_message(message: JsonValue) -> Result<Option<LiveServerMessage>, AIError> {
    let message: WireServerMessage = read_message(message)?;
    Ok(if let Some(content) = message.server_content {
        Some(LiveServerMessage::ServerContent(Box::new(content)))
    } else if let Some(call) = message.tool_call {
        Some(LiveServerMessage::ToolCall {
            function_calls: call.function_calls.unwrap_or_default(),
        })
    } else if let Some(cancellation) = message.tool_call_cancellation {
        Some(LiveServerMessage::ToolCallCancellation {
            function_ids: cancellation.ids.unwrap_or_default(),
        })
    } else if let Some(notice) = message.go_away {
        Some(LiveServerMessage::GoingAwayNotice {
            time_left: seconds_of(notice.time_left.as_deref()),
        })
    } else {
        message
            .session_resumption_update
            .map(LiveServerMessage::SessionResumptionUpdate)
    })
}

enum Heard {
    Text(String),
    Nothing,
    End(Result<(), AIError>),
}

fn heard(event: Option<StreamEvent>) -> Heard {
    match event {
        Some(StreamEvent::Text(text)) => Heard::Text(text),
        Some(StreamEvent::Binary(bytes)) => {
            Heard::Text(String::from_utf8_lossy(&bytes).into_owned())
        }
        Some(StreamEvent::Closed { code, .. }) if NORMAL_CLOSES.contains(&code) => {
            Heard::End(Ok(()))
        }
        Some(StreamEvent::Closed { code, reason }) => {
            Heard::End(Err(closed_by_server(code, &reason)))
        }
        Some(StreamEvent::Failed(error)) => Heard::End(Err(AIError::new(
            codes::FETCH_ERROR,
            format!("the Live session failed: {}", error.code),
        ))),
        Some(StreamEvent::Opened { .. } | StreamEvent::Chunk(_)) => Heard::Nothing,
        None => Heard::End(Ok(())),
    }
}

fn closed_by_server(code: u16, reason: &str) -> AIError {
    let reason = if reason.is_empty() {
        String::new()
    } else {
        format!(": {reason}")
    };
    AIError::new(
        codes::SESSION_CLOSED,
        format!("the server closed the Live session with the code {code}{reason}"),
    )
}

struct Session {
    ai: AI,
    setup: JsonValue,
    is_resumable: bool,
    connection: RefCell<Option<Connection>>,
    receiving: Mutex<()>,
    ended: Notify,
    app_deletion: RefCell<Option<Subscription>>,
}

impl Session {
    async fn connect(
        self: &Rc<Self>,
        resumption: Option<SessionResumptionConfig>,
    ) -> Result<(), AIError> {
        let opening = self.open(resumption);
        let connection = bounded("the Live session", SETUP_TIMEOUT, opening).await??;
        self.connection.replace(Some(connection));
        let session = Rc::downgrade(self);
        let deletion = self.ai.app.on_delete(move || {
            if let Some(session) = session.upgrade() {
                session.end();
            }
        });
        self.app_deletion.replace(Some(deletion));
        Ok(())
    }

    async fn open(
        &self,
        resumption: Option<SessionResumptionConfig>,
    ) -> Result<Connection, AIError> {
        let key = percent_encoded(&self.ai.app.options.api_key);
        let path = format!("{}?key={key}", self.ai.backend().socket_path());
        let url = join_url(&service_url(&self.ai).replacen("http", "ws", 1), &path);
        let mut request = StreamRequest::new("GET", &url);
        request.headers = identity_headers(&self.ai).await?;
        let mut connection = self.ai.transport.socket(request);
        match connection.next().await {
            Some(StreamEvent::Opened { .. }) => {}
            Some(StreamEvent::Failed(error)) => return Err(error.into()),
            Some(StreamEvent::Closed { code, reason }) => {
                return Err(closed_by_server(code, &reason));
            }
            _ => return Err(refused_setup()),
        }
        let mut setup = self.setup.clone();
        if let Some(resumption) = resumption {
            setup["sessionResumption"] = to_json(&resumption)?;
        }
        connection.send(SocketMessage::Text(json!({ "setup": setup }).to_string()));
        loop {
            match heard(connection.next().await) {
                Heard::Text(text) if parse_message(&text)?.get("setupComplete").is_some() => {
                    return Ok(connection);
                }
                Heard::Text(_) => return Err(refused_setup()),
                Heard::End(Err(error)) => return Err(error),
                Heard::End(Ok(())) => return Err(closed_by_server(1000, "")),
                Heard::Nothing => {}
            }
        }
    }

    fn end(&self) {
        self.connection.take();
        self.app_deletion.take();
        self.ended.notify_waiters();
    }

    fn is_closed(&self) -> bool {
        self.connection.borrow().is_none()
    }

    fn poll_event(&self, cx: &mut Context<'_>) -> Poll<Option<StreamEvent>> {
        match &mut *self.connection.borrow_mut() {
            Some(connection) => pin!(connection.next()).poll(cx),
            None => Poll::Ready(None),
        }
    }

    async fn receive(&self) -> Option<Result<LiveServerMessage, AIError>> {
        if self.is_closed() {
            return Some(Err(AIError::new(
                codes::SESSION_CLOSED,
                "the Live session is closed",
            )));
        }
        let mut ended = pin!(self.ended.notified());
        let _receiving = tokio::select! {
            () = &mut ended => return None,
            receiving = self.receiving.lock() => receiving,
        };
        loop {
            let event = tokio::select! {
                biased;
                () = &mut ended => return None,
                event = poll_fn(|cx| self.poll_event(cx)) => event,
            };
            match heard(event) {
                Heard::Nothing => {}
                Heard::End(end) => {
                    self.end();
                    return end.err().map(Err);
                }
                Heard::Text(text) => match parse_message(&text).and_then(live_message) {
                    Ok(Some(message)) => return Some(Ok(message)),
                    Ok(None) => log(
                        LogLevel::Warn,
                        "firebase-ai",
                        "the Live session got a message of an unknown kind",
                    ),
                    Err(error) => return Some(Err(error)),
                },
            }
        }
    }

    fn write(&self, message: &JsonValue) -> Result<(), AIError> {
        let connection = self.connection.borrow();
        let is_sent = connection
            .as_ref()
            .is_some_and(|connection| connection.send(SocketMessage::Text(message.to_string())));
        if is_sent {
            Ok(())
        } else {
            Err(AIError::new(
                codes::REQUEST_ERROR,
                "the Live session is closed",
            ))
        }
    }
}

fn refused_setup() -> AIError {
    AIError::new(
        codes::RESPONSE_ERROR,
        "the server did not complete the setup of the Live session",
    )
}

fn percent_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Clone)]
pub struct LiveSession(Rc<Session>);

impl LiveSession {
    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    pub async fn resume_session(
        &self,
        resumption: Option<SessionResumptionConfig>,
    ) -> Result<(), AIError> {
        if !self.0.is_resumable {
            return Err(AIError::new(
                codes::UNSUPPORTED,
                "the Live session was opened without a sessionResumption config",
            ));
        }
        self.0.end();
        self.0.connect(resumption).await
    }

    pub fn send(
        &self,
        message: impl Into<MessageInput>,
        turn_complete: bool,
    ) -> Result<(), AIError> {
        let content = format_new_content(message.into())?;
        self.0.write(&json!({
            "clientContent": { "turns": [content], "turnComplete": turn_complete },
        }))
    }

    pub fn send_text_realtime(&self, text: &str) -> Result<(), AIError> {
        self.send_realtime(json!({ "text": text }))
    }

    pub fn send_audio_realtime(&self, audio: &GenerativeContentBlob) -> Result<(), AIError> {
        self.send_realtime(json!({ "audio": audio }))
    }

    pub fn send_video_realtime(&self, video: &GenerativeContentBlob) -> Result<(), AIError> {
        self.send_realtime(json!({ "video": video }))
    }

    pub fn send_start_activity_realtime(&self) -> Result<(), AIError> {
        self.send_realtime(json!({ "activityStart": {} }))
    }

    pub fn send_stop_activity_realtime(&self) -> Result<(), AIError> {
        self.send_realtime(json!({ "activityEnd": {} }))
    }

    pub fn send_function_responses(
        &self,
        function_responses: &[FunctionResponse],
    ) -> Result<(), AIError> {
        self.0.write(&json!({
            "toolResponse": { "functionResponses": function_responses },
        }))
    }

    pub async fn receive(&self) -> Option<Result<LiveServerMessage, AIError>> {
        self.0.receive().await
    }

    pub fn close(&self) {
        self.0.end();
    }

    fn send_realtime(&self, input: JsonValue) -> Result<(), AIError> {
        self.0.write(&json!({ "realtimeInput": input }))
    }
}

fn wire_realtime_input(config: &RealtimeInputConfig) -> Result<JsonValue, AIError> {
    let mut wire = to_json(config)?;
    if let Some(JsonValue::Object(detection)) = wire.get_mut("automaticActivityDetection") {
        for (name, wire_name, prefix) in [
            ("startSensitivity", "startOfSpeechSensitivity", "START_"),
            ("endSensitivity", "endOfSpeechSensitivity", "END_"),
        ] {
            if let Some(JsonValue::String(sensitivity)) = detection.remove(name) {
                let value = JsonValue::String(format!("{prefix}{sensitivity}"));
                detection.insert(wire_name.to_owned(), value);
            }
        }
    }
    Ok(wire)
}

#[derive(Clone)]
pub struct LiveGenerativeModel {
    ai: AI,
    pub model: String,
    pub params: LiveModelParams,
}

impl LiveGenerativeModel {
    pub fn new(ai: &AI, params: LiveModelParams) -> Result<Self, AIError> {
        Ok(Self {
            model: model_name(ai, &params.model)?,
            ai: ai.clone(),
            params,
        })
    }

    pub async fn connect(
        &self,
        session_resumption: Option<SessionResumptionConfig>,
    ) -> Result<LiveSession, AIError> {
        let session = Rc::new(Session {
            ai: self.ai.clone(),
            setup: self.setup()?,
            is_resumable: session_resumption.is_some(),
            connection: RefCell::default(),
            receiving: Mutex::default(),
            ended: Notify::new(),
            app_deletion: RefCell::default(),
        });
        session.connect(session_resumption).await?;
        Ok(LiveSession(session))
    }

    fn setup(&self) -> Result<JsonValue, AIError> {
        let resource = self
            .ai
            .backend()
            .resource_path(&self.ai.app.options.project_id);
        let mut config = self.params.generation_config.clone();
        let moved = [
            (
                "inputAudioTranscription",
                config
                    .input_audio_transcription
                    .take()
                    .map(|value| to_json(&value)),
            ),
            (
                "outputAudioTranscription",
                config
                    .output_audio_transcription
                    .take()
                    .map(|value| to_json(&value)),
            ),
            (
                "contextWindowCompression",
                config
                    .context_window_compression
                    .take()
                    .map(|value| to_json(&value)),
            ),
            (
                "realtimeInputConfig",
                config
                    .realtime_input_config
                    .take()
                    .map(|value| wire_realtime_input(&value)),
            ),
            ("tools", self.params.tools.as_ref().map(to_json)),
            ("toolConfig", self.params.tool_config.as_ref().map(to_json)),
            (
                "systemInstruction",
                self.params
                    .system_instruction
                    .clone()
                    .map(|instruction| to_json(&as_system(instruction))),
            ),
        ];
        let mut generation_config = to_json(&config)?;
        write_top_k(&mut generation_config, self.ai.backend().is_google_ai());
        let mut setup = json!({
            "model": format!("{resource}/{}", self.model),
            "generationConfig": generation_config,
        });
        for (name, value) in moved {
            if let Some(value) = value {
                setup[name] = value?;
            }
        }
        Ok(setup)
    }
}
