use nsh_firebase_core::logging::{LogLevel, log};
use tokio::sync::Mutex;

use crate::{
    content::{Content, MessageInput, format_new_content, validate_chat_history},
    endpoint::Endpoint,
    enums::Role,
    error::AIError,
    requests::RequestOptions,
    response::GenerateContentResponse,
    stream::{GenerateContentStreamResult, StreamWatch},
};

struct Streaming {
    message: Content,
    added: Vec<Content>,
    watch: StreamWatch,
}

struct State {
    history: Vec<Content>,
    streaming: Option<Streaming>,
}

impl State {
    async fn settle(&mut self) {
        let Some(streaming) = &self.streaming else {
            return;
        };
        let whole = streaming.watch.settle().await;
        let Some(streaming) = self.streaming.take() else {
            return;
        };
        match whole {
            Some(Ok(response)) => self.record(streaming.message, streaming.added, &response),
            Some(Err(error)) => log(
                LogLevel::Warn,
                "firebase-ai",
                &format!("the message is not in the chat's history: {}", error.code),
            ),
            None => {}
        }
    }

    fn with_message(&self, message: &Content) -> Vec<Content> {
        self.history.iter().chain([message]).cloned().collect()
    }

    fn record(
        &mut self,
        message: Content,
        added: Vec<Content>,
        response: &GenerateContentResponse,
    ) {
        let Some(candidate) = response.first_candidate() else {
            if let Some(blocked) = response.block_message() {
                log(
                    LogLevel::Warn,
                    "firebase-ai",
                    &format!("the message is not in the chat's history: {blocked}"),
                );
            }
            return;
        };
        let content = candidate.content.clone().unwrap_or_default();
        self.history.push(message);
        self.history.extend(added);
        self.history.push(Content {
            role: content.role.or(Some(Role::Model)),
            parts: content.parts,
        });
    }
}

struct Chat {
    endpoint: Endpoint,
    request_options: RequestOptions,
    state: Mutex<State>,
}

impl Chat {
    fn new(
        endpoint: Endpoint,
        history: Vec<Content>,
        request_options: RequestOptions,
    ) -> Result<Self, AIError> {
        validate_chat_history(&history)?;
        Ok(Self {
            endpoint,
            request_options,
            state: Mutex::new(State {
                history,
                streaming: None,
            }),
        })
    }

    async fn get_history(&self) -> Vec<Content> {
        let mut state = self.state.lock().await;
        state.settle().await;
        state.history.clone()
    }

    async fn send_message(
        &self,
        message: MessageInput,
        options: RequestOptions,
    ) -> Result<GenerateContentResponse, AIError> {
        let mut state = self.state.lock().await;
        state.settle().await;
        let message = format_new_content(message)?;
        let contents = state.with_message(&message);
        let options = options.over(&self.request_options);
        let answered = self.endpoint.generate(&contents, &options).await?;
        state.record(message, answered.added, &answered.result);
        Ok(answered.result)
    }

    async fn send_message_stream(
        &self,
        message: MessageInput,
        options: RequestOptions,
    ) -> Result<GenerateContentStreamResult, AIError> {
        let mut state = self.state.lock().await;
        state.settle().await;
        let message = format_new_content(message)?;
        let contents = state.with_message(&message);
        let options = options.over(&self.request_options);
        let answered = self.endpoint.stream(&contents, &options).await?;
        state.streaming = Some(Streaming {
            message,
            added: answered.added,
            watch: answered.result.watch().await,
        });
        Ok(answered.result)
    }
}

macro_rules! chat_session {
    ($name:ident) => {
        pub struct $name(Chat);

        impl $name {
            pub(crate) fn new(
                endpoint: Endpoint,
                history: Vec<Content>,
                request_options: RequestOptions,
            ) -> Result<Self, AIError> {
                Chat::new(endpoint, history, request_options).map(Self)
            }

            pub async fn get_history(&self) -> Vec<Content> {
                self.0.get_history().await
            }

            pub async fn send_message(
                &self,
                message: impl Into<MessageInput>,
                options: RequestOptions,
            ) -> Result<GenerateContentResponse, AIError> {
                self.0.send_message(message.into(), options).await
            }

            pub async fn send_message_stream(
                &self,
                message: impl Into<MessageInput>,
                options: RequestOptions,
            ) -> Result<GenerateContentStreamResult, AIError> {
                self.0.send_message_stream(message.into(), options).await
            }
        }
    };
}

chat_session!(ChatSession);
chat_session!(TemplateChatSession);
