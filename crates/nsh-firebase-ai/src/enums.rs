use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! wire_enum {
    ($name:ident { $($variant:ident = $wire:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            Unknown(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(wire) => wire,
                }
            }
        }

        impl From<&str> for $name {
            fn from(wire: &str) -> Self {
                match wire {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(wire.to_owned()),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(|wire| Self::from(wire.as_str()))
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendType {
    AgentPlatform,
    GoogleAi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerErrorKind {
    InvalidApiKey,
    UnsupportedUserLocation,
    ServiceApiNotEnabled,
    QuotaExceeded,
    ServerError,
}

wire_enum!(Role {
    User = "user",
    Model = "model",
    Function = "function",
    System = "system",
});

wire_enum!(HarmCategory {
    HateSpeech = "HARM_CATEGORY_HATE_SPEECH",
    SexuallyExplicit = "HARM_CATEGORY_SEXUALLY_EXPLICIT",
    Harassment = "HARM_CATEGORY_HARASSMENT",
    DangerousContent = "HARM_CATEGORY_DANGEROUS_CONTENT",
    ImageHate = "HARM_CATEGORY_IMAGE_HATE",
    ImageDangerousContent = "HARM_CATEGORY_IMAGE_DANGEROUS_CONTENT",
    ImageHarassment = "HARM_CATEGORY_IMAGE_HARASSMENT",
    ImageSexuallyExplicit = "HARM_CATEGORY_IMAGE_SEXUALLY_EXPLICIT",
});

wire_enum!(HarmBlockThreshold {
    BlockLowAndAbove = "BLOCK_LOW_AND_ABOVE",
    BlockMediumAndAbove = "BLOCK_MEDIUM_AND_ABOVE",
    BlockOnlyHigh = "BLOCK_ONLY_HIGH",
    BlockNone = "BLOCK_NONE",
    Off = "OFF",
});

wire_enum!(HarmBlockMethod {
    Severity = "SEVERITY",
    Probability = "PROBABILITY",
});

wire_enum!(HarmProbability {
    Negligible = "NEGLIGIBLE",
    Low = "LOW",
    Medium = "MEDIUM",
    High = "HIGH",
});

wire_enum!(HarmSeverity {
    Negligible = "HARM_SEVERITY_NEGLIGIBLE",
    Low = "HARM_SEVERITY_LOW",
    Medium = "HARM_SEVERITY_MEDIUM",
    High = "HARM_SEVERITY_HIGH",
    Unsupported = "HARM_SEVERITY_UNSUPPORTED",
});

wire_enum!(BlockReason {
    Safety = "SAFETY",
    Other = "OTHER",
    Blocklist = "BLOCKLIST",
    ProhibitedContent = "PROHIBITED_CONTENT",
    ImageSafety = "IMAGE_SAFETY",
});

wire_enum!(FinishReason {
    Stop = "STOP",
    MaxTokens = "MAX_TOKENS",
    Safety = "SAFETY",
    Recitation = "RECITATION",
    Other = "OTHER",
    Blocklist = "BLOCKLIST",
    ProhibitedContent = "PROHIBITED_CONTENT",
    Spii = "SPII",
    MalformedFunctionCall = "MALFORMED_FUNCTION_CALL",
    ImageSafety = "IMAGE_SAFETY",
    ImageProhibitedContent = "IMAGE_PROHIBITED_CONTENT",
    ImageOther = "IMAGE_OTHER",
    NoImage = "NO_IMAGE",
    ImageRecitation = "IMAGE_RECITATION",
    Language = "LANGUAGE",
    UnexpectedToolCall = "UNEXPECTED_TOOL_CALL",
    TooManyToolCalls = "TOO_MANY_TOOL_CALLS",
    MissingThoughtSignature = "MISSING_THOUGHT_SIGNATURE",
    MalformedResponse = "MALFORMED_RESPONSE",
});

wire_enum!(FunctionCallingMode {
    Auto = "AUTO",
    Any = "ANY",
    None = "NONE",
});

wire_enum!(Modality {
    Unspecified = "MODALITY_UNSPECIFIED",
    Text = "TEXT",
    Image = "IMAGE",
    Video = "VIDEO",
    Audio = "AUDIO",
    Document = "DOCUMENT",
});

wire_enum!(ResponseModality {
    Text = "TEXT",
    Image = "IMAGE",
    Audio = "AUDIO",
});

wire_enum!(MediaResolution {
    Unspecified = "MEDIA_RESOLUTION_UNSPECIFIED",
    Low = "MEDIA_RESOLUTION_LOW",
    Medium = "MEDIA_RESOLUTION_MEDIUM",
    High = "MEDIA_RESOLUTION_HIGH",
    UltraHigh = "MEDIA_RESOLUTION_ULTRA_HIGH",
});

wire_enum!(InferenceMode {
    PreferOnDevice = "prefer_on_device",
    OnlyOnDevice = "only_on_device",
    OnlyInCloud = "only_in_cloud",
});

wire_enum!(Outcome {
    Unspecified = "OUTCOME_UNSPECIFIED",
    Ok = "OUTCOME_OK",
    Failed = "OUTCOME_FAILED",
    DeadlineExceeded = "OUTCOME_DEADLINE_EXCEEDED",
});

wire_enum!(Language {
    Unspecified = "LANGUAGE_UNSPECIFIED",
    Python = "PYTHON",
});

wire_enum!(ThinkingLevel {
    Minimal = "MINIMAL",
    Low = "LOW",
    Medium = "MEDIUM",
    High = "HIGH",
});

wire_enum!(UrlRetrievalStatus {
    Unspecified = "URL_RETRIEVAL_STATUS_UNSPECIFIED",
    Success = "URL_RETRIEVAL_STATUS_SUCCESS",
    Error = "URL_RETRIEVAL_STATUS_ERROR",
    Paywall = "URL_RETRIEVAL_STATUS_PAYWALL",
    Unsafe = "URL_RETRIEVAL_STATUS_UNSAFE",
});

wire_enum!(ImageConfigAspectRatio {
    Square1x1 = "1:1",
    Portrait9x16 = "9:16",
    Landscape16x9 = "16:9",
    Portrait3x4 = "3:4",
    Landscape4x3 = "4:3",
    Portrait2x3 = "2:3",
    Landscape3x2 = "3:2",
    Portrait4x5 = "4:5",
    Landscape5x4 = "5:4",
    Portrait1x4 = "1:4",
    Landscape4x1 = "4:1",
    Portrait1x8 = "1:8",
    Landscape8x1 = "8:1",
    Ultrawide21x9 = "21:9",
});

wire_enum!(ImageConfigImageSize {
    Size512 = "512",
    Size1k = "1K",
    Size2k = "2K",
    Size4k = "4K",
});

wire_enum!(ActivityHandling {
    Interrupt = "START_OF_ACTIVITY_INTERRUPTS",
    NoInterrupt = "NO_INTERRUPTION",
});

wire_enum!(TurnCoverage {
    OnlyActivity = "TURN_INCLUDES_ONLY_ACTIVITY",
    AllInput = "TURN_INCLUDES_ALL_INPUT",
    AudioActivityAndAllVideo = "TURN_INCLUDES_AUDIO_ACTIVITY_AND_ALL_VIDEO",
});

wire_enum!(Sensitivity {
    Low = "SENSITIVITY_LOW",
    High = "SENSITIVITY_HIGH",
});

wire_enum!(SchemaType {
    String = "string",
    Number = "number",
    Integer = "integer",
    Boolean = "boolean",
    Array = "array",
    Object = "object",
});
