use std::{future::Future, pin::Pin, rc::Rc, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

use crate::{
    content::{Content, MessageInput},
    enums::{
        ActivityHandling, FunctionCallingMode, HarmBlockMethod, HarmBlockThreshold, HarmCategory,
        ImageConfigAspectRatio, ImageConfigImageSize, InferenceMode, MediaResolution,
        ResponseModality, Sensitivity, ThinkingLevel, TurnCoverage,
    },
    error::AIError,
    schema::{JsonSchema, Schema},
};

record! {
    ThinkingConfig {
        thinking_budget: i64,
        thinking_level: ThinkingLevel,
        include_thoughts: bool,
    }
    ImageConfig {
        aspect_ratio: ImageConfigAspectRatio,
        image_size: ImageConfigImageSize,
    }
    PrebuiltVoiceConfig {
        voice_name: String,
    }
    VoiceConfig {
        prebuilt_voice_config: PrebuiltVoiceConfig,
    }
    SpeakerVoiceConfig {
        speaker: String,
        voice_config: VoiceConfig,
    }
    MultiSpeakerVoiceConfig {
        speaker_voice_configs: Vec<SpeakerVoiceConfig>,
    }
    SpeechConfig {
        voice_config: VoiceConfig,
        multi_speaker_voice_config: MultiSpeakerVoiceConfig,
        language_code: String,
    }
    GenerationConfig {
        candidate_count: u32,
        stop_sequences: Vec<String>,
        max_output_tokens: u32,
        temperature: f64,
        top_p: f64,
        top_k: f64,
        presence_penalty: f64,
        frequency_penalty: f64,
        response_mime_type: String,
        response_schema: Schema,
        response_json_schema: JsonSchema,
        response_modalities: Vec<ResponseModality>,
        media_resolution: MediaResolution,
        speech_config: SpeechConfig,
        thinking_config: ThinkingConfig,
        image_config: ImageConfig,
    }
    AudioTranscriptionConfig {}
    SlidingWindow {
        target_tokens: u32,
    }
    ContextWindowCompressionConfig {
        trigger_tokens: u32,
        sliding_window: SlidingWindow,
    }
    SessionResumptionConfig {
        handle: String,
    }
    ActivityDetectionConfig {
        start_sensitivity: Sensitivity,
        end_sensitivity: Sensitivity,
        prefix_padding_ms: u32,
        silence_duration_ms: u32,
        disabled: bool,
    }
    RealtimeInputConfig {
        automatic_activity_detection: ActivityDetectionConfig,
        activity_handling: ActivityHandling,
        turn_coverage: TurnCoverage,
    }
    LiveGenerationConfig {
        speech_config: SpeechConfig,
        max_output_tokens: u32,
        temperature: f64,
        top_p: f64,
        top_k: f64,
        presence_penalty: f64,
        frequency_penalty: f64,
        response_modalities: Vec<ResponseModality>,
        media_resolution: MediaResolution,
        input_audio_transcription: AudioTranscriptionConfig,
        output_audio_transcription: AudioTranscriptionConfig,
        context_window_compression: ContextWindowCompressionConfig,
        realtime_input_config: RealtimeInputConfig,
    }
    LatLng {
        latitude: f64,
        longitude: f64,
    }
    RetrievalConfig {
        lat_lng: LatLng,
        language_code: String,
    }
    FunctionCallingConfig {
        mode: FunctionCallingMode,
        allowed_function_names: Vec<String>,
    }
    ToolConfig {
        function_calling_config: FunctionCallingConfig,
        retrieval_config: RetrievalConfig,
    }
    GoogleSearch {}
    GoogleMaps {}
    CodeExecution {}
    UrlContext {}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetySetting {
    pub category: HarmCategory,
    pub threshold: HarmBlockThreshold,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<HarmBlockMethod>,
}

type FunctionFuture = Pin<Box<dyn Future<Output = Result<JsonValue, AIError>>>>;

#[derive(Clone)]
pub struct FunctionReference(Rc<dyn Fn(Map<String, JsonValue>) -> FunctionFuture>);

impl FunctionReference {
    pub fn new<F, R>(function: F) -> Self
    where
        F: Fn(Map<String, JsonValue>) -> R + 'static,
        R: Future<Output = Result<JsonValue, AIError>> + 'static,
    {
        Self(Rc::new(move |args| Box::pin(function(args))))
    }

    pub(crate) async fn call(
        &self,
        args: Map<String, JsonValue>,
    ) -> Result<Map<String, JsonValue>, AIError> {
        Ok(match (self.0)(args).await? {
            JsonValue::Object(response) => response,
            value => Map::from_iter([("result".to_owned(), value)]),
        })
    }
}

impl std::fmt::Debug for FunctionReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FunctionReference")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FunctionDeclaration {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Schema>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters_json_schema: Option<JsonSchema>,
    #[serde(skip)]
    pub function_reference: Option<FunctionReference>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tool {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_declarations: Option<Vec<FunctionDeclaration>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub google_search: Option<GoogleSearch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub google_maps: Option<GoogleMaps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_execution: Option<CodeExecution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_context: Option<UrlContext>,
}

impl Tool {
    pub fn function_declarations(declarations: Vec<FunctionDeclaration>) -> Self {
        Self {
            function_declarations: Some(declarations),
            ..Self::default()
        }
    }

    pub fn google_search() -> Self {
        Self {
            google_search: Some(GoogleSearch {}),
            ..Self::default()
        }
    }

    pub fn google_maps() -> Self {
        Self {
            google_maps: Some(GoogleMaps {}),
            ..Self::default()
        }
    }

    pub fn code_execution() -> Self {
        Self {
            code_execution: Some(CodeExecution {}),
            ..Self::default()
        }
    }

    pub fn url_context() -> Self {
        Self {
            url_context: Some(UrlContext {}),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TemplateFunctionDeclaration {
    pub name: String,
    pub parameters: Option<JsonSchema>,
    #[serde(skip)]
    pub function_reference: Option<FunctionReference>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateTool {
    pub function_declarations: Vec<TemplateFunctionDeclaration>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateToolConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieval_config: Option<RetrievalConfig>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelParams {
    pub model: String,
    pub generation_config: GenerationConfig,
    pub safety_settings: Vec<SafetySetting>,
    pub tools: Option<Vec<Tool>>,
    pub tool_config: Option<ToolConfig>,
    pub system_instruction: Option<Content>,
    pub mode: Option<InferenceMode>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveModelParams {
    pub model: String,
    pub generation_config: LiveGenerationConfig,
    pub tools: Option<Vec<Tool>>,
    pub tool_config: Option<ToolConfig>,
    pub system_instruction: Option<Content>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenerateContentRequest {
    pub contents: Vec<Content>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_config: Option<GenerationConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safety_settings: Option<Vec<SafetySetting>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_config: Option<ToolConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_instruction: Option<Content>,
}

#[derive(Debug, Clone)]
pub enum ContentRequest {
    Message(MessageInput),
    Full(Box<GenerateContentRequest>),
}

impl<T: Into<MessageInput>> From<T> for ContentRequest {
    fn from(message: T) -> Self {
        Self::Message(message.into())
    }
}

impl From<GenerateContentRequest> for ContentRequest {
    fn from(request: GenerateContentRequest) -> Self {
        Self::Full(Box::new(request))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartChatParams {
    pub history: Vec<Content>,
    pub generation_config: Option<GenerationConfig>,
    pub safety_settings: Option<Vec<SafetySetting>>,
    pub tools: Option<Vec<Tool>>,
    pub tool_config: Option<ToolConfig>,
    pub system_instruction: Option<Content>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateRequest {
    pub template_id: String,
    pub template_variables: Map<String, JsonValue>,
    pub tool_config: Option<TemplateToolConfig>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartTemplateChatParams {
    pub template_id: String,
    pub template_variables: Map<String, JsonValue>,
    pub history: Vec<Content>,
    pub tools: Option<Vec<TemplateTool>>,
    pub tool_config: Option<TemplateToolConfig>,
    pub generation_config: Option<GenerationConfig>,
    pub safety_settings: Option<Vec<SafetySetting>>,
    pub system_instruction: Option<Content>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestOptions {
    pub timeout: Option<Duration>,
    pub base_url: Option<String>,
    pub max_sequential_function_calls: Option<u32>,
}

impl RequestOptions {
    pub(crate) fn over(self, base: &Self) -> Self {
        Self {
            timeout: self.timeout.or(base.timeout),
            base_url: self.base_url.or_else(|| base.base_url.clone()),
            max_sequential_function_calls: self
                .max_sequential_function_calls
                .or(base.max_sequential_function_calls),
        }
    }
}
