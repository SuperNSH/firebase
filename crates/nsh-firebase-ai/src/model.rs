use nsh_firebase_core::{
    logging::{LogLevel, log},
    wire_gen::codes::ai as codes,
};
use serde_json::{Value as JsonValue, json};

use crate::{
    ai::AI,
    chat::ChatSession,
    content::{Content, format_new_content},
    endpoint::{Endpoint, generate_stream, tool_references},
    enums::{InferenceMode, MediaResolution, Role},
    error::AIError,
    on_device,
    requests::{
        ContentRequest, GenerateContentRequest, GenerationConfig, ModelParams, RequestOptions,
        StartChatParams,
    },
    response::{CountTokensResponse, GenerateContentResponse},
    stream::GenerateContentStreamResult,
    transport::{ModelCall, call_model, read_message, require_options, timeout_of},
};

pub(crate) fn model_name(ai: &AI, model: &str) -> Result<String, AIError> {
    if model.is_empty() {
        return Err(AIError::new(codes::NO_MODEL, "a model name is required"));
    }
    require_options(ai)?;
    Ok(ai.backend().model_name(model))
}

pub(crate) fn as_system(content: Content) -> Content {
    Content {
        role: content.role.or(Some(Role::System)),
        ..content
    }
}

pub(crate) fn to_json(value: &impl serde::Serialize) -> Result<JsonValue, AIError> {
    serde_json::to_value(value)
        .map_err(|_| AIError::new(codes::INVALID_CONTENT, "the request is not valid JSON"))
}

pub(crate) fn write_top_k(config: &mut JsonValue, is_rounded: bool) {
    let Some(top_k) = config.get("topK").and_then(JsonValue::as_f64) else {
        return;
    };
    if top_k.fract() != 0.0 {
        if !is_rounded {
            return;
        }
        log(
            LogLevel::Warn,
            "firebase-ai",
            "topK was rounded: the Gemini Developer API takes a whole number",
        );
    }
    config["topK"] = json!(top_k.round() as i64);
}

fn check_config(config: &GenerationConfig) -> Result<(), AIError> {
    let unsupported = |message: &str| Err(AIError::new(codes::UNSUPPORTED, message));
    let thinking = config.thinking_config.as_ref();
    if thinking.is_some_and(|thinking| {
        thinking.thinking_budget.is_some() && thinking.thinking_level.is_some()
    }) {
        return unsupported("thinkingBudget and thinkingLevel cannot both be set");
    }
    if config.response_schema.is_some() && config.response_json_schema.is_some() {
        return unsupported("responseSchema and responseJsonSchema cannot both be set");
    }
    if config.media_resolution == Some(MediaResolution::UltraHigh) {
        return unsupported(
            "MEDIA_RESOLUTION_ULTRA_HIGH is for single parts, not for a generationConfig",
        );
    }
    Ok(())
}

fn content_body(ai: &AI, mut request: GenerateContentRequest) -> Result<JsonValue, AIError> {
    let is_google_ai = ai.backend().is_google_ai();
    check_config(request.generation_config.get_or_insert_default())?;
    let settings = request.safety_settings.get_or_insert_default();
    if is_google_ai && settings.iter().any(|setting| setting.method.is_some()) {
        return Err(AIError::new(
            codes::UNSUPPORTED,
            "the Gemini Developer API does not support the method of a safety setting",
        ));
    }
    let mut body = to_json(&with_roles(request))?;
    write_top_k(&mut body["generationConfig"], is_google_ai);
    Ok(body)
}

fn with_roles(mut request: GenerateContentRequest) -> GenerateContentRequest {
    for content in &mut request.contents {
        content.role.get_or_insert(Role::User);
    }
    request.system_instruction = request.system_instruction.map(as_system);
    request
}

fn format_request(request: ContentRequest) -> Result<GenerateContentRequest, AIError> {
    Ok(match request {
        ContentRequest::Full(request) => *request,
        ContentRequest::Message(message) => GenerateContentRequest {
            contents: vec![format_new_content(message)?],
            ..GenerateContentRequest::default()
        },
    })
}

#[derive(Clone)]
pub struct GenerativeModel {
    ai: AI,
    pub model: String,
    pub params: ModelParams,
    pub request_options: RequestOptions,
}

impl GenerativeModel {
    pub fn new(
        ai: &AI,
        params: ModelParams,
        request_options: RequestOptions,
    ) -> Result<Self, AIError> {
        Ok(Self {
            model: model_name(ai, &params.model)?,
            ai: ai.clone(),
            params,
            request_options,
        })
    }

    pub async fn generate_content(
        &self,
        request: impl Into<ContentRequest>,
        options: RequestOptions,
    ) -> Result<GenerateContentResponse, AIError> {
        let mut request = self.request_of(request.into())?;
        let options = options.over(&self.request_options);
        if let Some(prompt) = self.on_device(&request).await? {
            return on_device::generate(prompt, timeout_of(&options)).await;
        }
        let contents = std::mem::take(&mut request.contents);
        let endpoint = self.endpoint(request);
        Ok(endpoint.generate(&contents, &options).await?.result)
    }

    pub async fn generate_content_stream(
        &self,
        request: impl Into<ContentRequest>,
        options: RequestOptions,
    ) -> Result<GenerateContentStreamResult, AIError> {
        let request = self.request_of(request.into())?;
        if let Some(prompt) = self.on_device(&request).await? {
            let limit = timeout_of(&options.over(&self.request_options));
            let response = on_device::generate(prompt, limit).await?;
            return Ok(GenerateContentStreamResult::whole(response));
        }
        let call = ModelCall {
            resource: &self.model,
            task: "streamGenerateContent",
            body: content_body(&self.ai, request)?,
            options: &options.over(&self.request_options),
        };
        generate_stream(&self.ai, call).await
    }

    pub async fn count_tokens(
        &self,
        request: impl Into<ContentRequest>,
        options: RequestOptions,
    ) -> Result<CountTokensResponse, AIError> {
        self.cloud_only("countTokens")?;
        let counted = to_json(&with_roles(format_request(request.into())?))?;
        let body = if self.ai.backend().is_google_ai() {
            let mut request = json!({ "model": self.model });
            if let (JsonValue::Object(into), JsonValue::Object(from)) = (&mut request, counted) {
                into.extend(from);
            }
            json!({ "generateContentRequest": request })
        } else {
            counted
        };
        let call = ModelCall {
            resource: &self.model,
            task: "countTokens",
            body,
            options: &options.over(&self.request_options),
        };
        read_message(call_model(&self.ai, call).await?)
    }

    pub fn start_chat(&self, params: StartChatParams) -> Result<ChatSession, AIError> {
        self.cloud_only("a chat")?;
        let defaults = self.defaults();
        let base = GenerateContentRequest {
            contents: Vec::new(),
            generation_config: params.generation_config.or(defaults.generation_config),
            safety_settings: params.safety_settings.or(defaults.safety_settings),
            tools: params.tools.or(defaults.tools),
            tool_config: params.tool_config.or(defaults.tool_config),
            system_instruction: params.system_instruction.or(defaults.system_instruction),
        };
        ChatSession::new(
            self.endpoint(base),
            params.history,
            self.request_options.clone(),
        )
    }

    fn defaults(&self) -> GenerateContentRequest {
        GenerateContentRequest {
            contents: Vec::new(),
            generation_config: Some(self.params.generation_config.clone()),
            safety_settings: Some(self.params.safety_settings.clone()),
            tools: self.params.tools.clone(),
            tool_config: self.params.tool_config.clone(),
            system_instruction: self.params.system_instruction.clone(),
        }
    }

    fn request_of(&self, request: ContentRequest) -> Result<GenerateContentRequest, AIError> {
        let request = format_request(request)?;
        let defaults = self.defaults();
        Ok(GenerateContentRequest {
            contents: request.contents,
            generation_config: request.generation_config.or(defaults.generation_config),
            safety_settings: request.safety_settings.or(defaults.safety_settings),
            tools: request.tools.or(defaults.tools),
            tool_config: request.tool_config.or(defaults.tool_config),
            system_instruction: request.system_instruction.or(defaults.system_instruction),
        })
    }

    async fn on_device(
        &self,
        request: &GenerateContentRequest,
    ) -> Result<Option<on_device::Prompt>, AIError> {
        match &self.params.mode {
            Some(mode) => on_device::route(mode, &content_body(&self.ai, request.clone())?).await,
            None => Ok(None),
        }
    }

    fn cloud_only(&self, what: &str) -> Result<(), AIError> {
        if self.params.mode == Some(InferenceMode::OnlyOnDevice) {
            return Err(on_device::unsupported(&format!(
                "{what} needs the model in the cloud"
            )));
        }
        Ok(())
    }

    fn endpoint(&self, base: GenerateContentRequest) -> Endpoint {
        let ai = self.ai.clone();
        let references = tool_references(base.tools.as_deref());
        Endpoint {
            ai: self.ai.clone(),
            resource: self.model.clone(),
            generate_task: "generateContent",
            stream_task: "streamGenerateContent",
            references,
            body_of: Box::new(move |contents| {
                let request = GenerateContentRequest {
                    contents,
                    ..base.clone()
                };
                content_body(&ai, request)
            }),
        }
    }
}
