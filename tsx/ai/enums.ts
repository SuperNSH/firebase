export const POSSIBLE_ROLES = ["user", "model", "function", "system"] as const;
export type Role = (typeof POSSIBLE_ROLES)[number];

export const BackendType = {
  AGENT_PLATFORM: "AGENT_PLATFORM",
  GOOGLE_AI: "GOOGLE_AI",
} as const;
export type BackendType = (typeof BackendType)[keyof typeof BackendType];

export const HarmCategory = {
  HARM_CATEGORY_HATE_SPEECH: "HARM_CATEGORY_HATE_SPEECH",
  HARM_CATEGORY_SEXUALLY_EXPLICIT: "HARM_CATEGORY_SEXUALLY_EXPLICIT",
  HARM_CATEGORY_HARASSMENT: "HARM_CATEGORY_HARASSMENT",
  HARM_CATEGORY_DANGEROUS_CONTENT: "HARM_CATEGORY_DANGEROUS_CONTENT",
  HARM_CATEGORY_IMAGE_HATE: "HARM_CATEGORY_IMAGE_HATE",
  HARM_CATEGORY_IMAGE_DANGEROUS_CONTENT: "HARM_CATEGORY_IMAGE_DANGEROUS_CONTENT",
  HARM_CATEGORY_IMAGE_HARASSMENT: "HARM_CATEGORY_IMAGE_HARASSMENT",
  HARM_CATEGORY_IMAGE_SEXUALLY_EXPLICIT: "HARM_CATEGORY_IMAGE_SEXUALLY_EXPLICIT",
} as const;
export type HarmCategory = (typeof HarmCategory)[keyof typeof HarmCategory];

export const HarmBlockThreshold = {
  BLOCK_LOW_AND_ABOVE: "BLOCK_LOW_AND_ABOVE",
  BLOCK_MEDIUM_AND_ABOVE: "BLOCK_MEDIUM_AND_ABOVE",
  BLOCK_ONLY_HIGH: "BLOCK_ONLY_HIGH",
  BLOCK_NONE: "BLOCK_NONE",
  OFF: "OFF",
} as const;
export type HarmBlockThreshold = (typeof HarmBlockThreshold)[keyof typeof HarmBlockThreshold];

export const HarmBlockMethod = {
  SEVERITY: "SEVERITY",
  PROBABILITY: "PROBABILITY",
} as const;
export type HarmBlockMethod = (typeof HarmBlockMethod)[keyof typeof HarmBlockMethod];

export const HarmProbability = {
  NEGLIGIBLE: "NEGLIGIBLE",
  LOW: "LOW",
  MEDIUM: "MEDIUM",
  HIGH: "HIGH",
} as const;
export type HarmProbability = (typeof HarmProbability)[keyof typeof HarmProbability];

export const HarmSeverity = {
  HARM_SEVERITY_NEGLIGIBLE: "HARM_SEVERITY_NEGLIGIBLE",
  HARM_SEVERITY_LOW: "HARM_SEVERITY_LOW",
  HARM_SEVERITY_MEDIUM: "HARM_SEVERITY_MEDIUM",
  HARM_SEVERITY_HIGH: "HARM_SEVERITY_HIGH",
  HARM_SEVERITY_UNSUPPORTED: "HARM_SEVERITY_UNSUPPORTED",
} as const;
export type HarmSeverity = (typeof HarmSeverity)[keyof typeof HarmSeverity];

export const BlockReason = {
  SAFETY: "SAFETY",
  OTHER: "OTHER",
  BLOCKLIST: "BLOCKLIST",
  PROHIBITED_CONTENT: "PROHIBITED_CONTENT",
  IMAGE_SAFETY: "IMAGE_SAFETY",
} as const;
export type BlockReason = (typeof BlockReason)[keyof typeof BlockReason];

export const FinishReason = {
  STOP: "STOP",
  MAX_TOKENS: "MAX_TOKENS",
  SAFETY: "SAFETY",
  RECITATION: "RECITATION",
  OTHER: "OTHER",
  BLOCKLIST: "BLOCKLIST",
  PROHIBITED_CONTENT: "PROHIBITED_CONTENT",
  SPII: "SPII",
  MALFORMED_FUNCTION_CALL: "MALFORMED_FUNCTION_CALL",
  IMAGE_SAFETY: "IMAGE_SAFETY",
  IMAGE_PROHIBITED_CONTENT: "IMAGE_PROHIBITED_CONTENT",
  IMAGE_OTHER: "IMAGE_OTHER",
  NO_IMAGE: "NO_IMAGE",
  IMAGE_RECITATION: "IMAGE_RECITATION",
  LANGUAGE: "LANGUAGE",
  UNEXPECTED_TOOL_CALL: "UNEXPECTED_TOOL_CALL",
  TOO_MANY_TOOL_CALLS: "TOO_MANY_TOOL_CALLS",
  MISSING_THOUGHT_SIGNATURE: "MISSING_THOUGHT_SIGNATURE",
  MALFORMED_RESPONSE: "MALFORMED_RESPONSE",
} as const;
export type FinishReason = (typeof FinishReason)[keyof typeof FinishReason];

export const FunctionCallingMode = {
  AUTO: "AUTO",
  ANY: "ANY",
  NONE: "NONE",
} as const;
export type FunctionCallingMode = (typeof FunctionCallingMode)[keyof typeof FunctionCallingMode];

export const Modality = {
  MODALITY_UNSPECIFIED: "MODALITY_UNSPECIFIED",
  TEXT: "TEXT",
  IMAGE: "IMAGE",
  VIDEO: "VIDEO",
  AUDIO: "AUDIO",
  DOCUMENT: "DOCUMENT",
} as const;
export type Modality = (typeof Modality)[keyof typeof Modality];

export const ResponseModality = {
  TEXT: "TEXT",
  IMAGE: "IMAGE",
  AUDIO: "AUDIO",
} as const;
export type ResponseModality = (typeof ResponseModality)[keyof typeof ResponseModality];

export const MediaResolution = {
  MEDIA_RESOLUTION_UNSPECIFIED: "MEDIA_RESOLUTION_UNSPECIFIED",
  MEDIA_RESOLUTION_LOW: "MEDIA_RESOLUTION_LOW",
  MEDIA_RESOLUTION_MEDIUM: "MEDIA_RESOLUTION_MEDIUM",
  MEDIA_RESOLUTION_HIGH: "MEDIA_RESOLUTION_HIGH",
  MEDIA_RESOLUTION_ULTRA_HIGH: "MEDIA_RESOLUTION_ULTRA_HIGH",
} as const;
export type MediaResolution = (typeof MediaResolution)[keyof typeof MediaResolution];

export const InferenceMode = {
  PREFER_ON_DEVICE: "prefer_on_device",
  ONLY_ON_DEVICE: "only_on_device",
  ONLY_IN_CLOUD: "only_in_cloud",
} as const;
export type InferenceMode = (typeof InferenceMode)[keyof typeof InferenceMode];

export const Outcome = {
  UNSPECIFIED: "OUTCOME_UNSPECIFIED",
  OK: "OUTCOME_OK",
  FAILED: "OUTCOME_FAILED",
  DEADLINE_EXCEEDED: "OUTCOME_DEADLINE_EXCEEDED",
} as const;
export type Outcome = (typeof Outcome)[keyof typeof Outcome];

export const Language = {
  UNSPECIFIED: "LANGUAGE_UNSPECIFIED",
  PYTHON: "PYTHON",
} as const;
export type Language = (typeof Language)[keyof typeof Language];

export const ThinkingLevel = {
  MINIMAL: "MINIMAL",
  LOW: "LOW",
  MEDIUM: "MEDIUM",
  HIGH: "HIGH",
} as const;
export type ThinkingLevel = (typeof ThinkingLevel)[keyof typeof ThinkingLevel];

export const URLRetrievalStatus = {
  URL_RETRIEVAL_STATUS_UNSPECIFIED: "URL_RETRIEVAL_STATUS_UNSPECIFIED",
  URL_RETRIEVAL_STATUS_SUCCESS: "URL_RETRIEVAL_STATUS_SUCCESS",
  URL_RETRIEVAL_STATUS_ERROR: "URL_RETRIEVAL_STATUS_ERROR",
  URL_RETRIEVAL_STATUS_PAYWALL: "URL_RETRIEVAL_STATUS_PAYWALL",
  URL_RETRIEVAL_STATUS_UNSAFE: "URL_RETRIEVAL_STATUS_UNSAFE",
} as const;
export type URLRetrievalStatus = (typeof URLRetrievalStatus)[keyof typeof URLRetrievalStatus];

export const ImageConfigAspectRatio = {
  SQUARE_1x1: "1:1",
  PORTRAIT_9x16: "9:16",
  LANDSCAPE_16x9: "16:9",
  PORTRAIT_3x4: "3:4",
  LANDSCAPE_4x3: "4:3",
  PORTRAIT_2x3: "2:3",
  LANDSCAPE_3x2: "3:2",
  PORTRAIT_4x5: "4:5",
  LANDSCAPE_5x4: "5:4",
  PORTRAIT_1x4: "1:4",
  LANDSCAPE_4x1: "4:1",
  PORTRAIT_1x8: "1:8",
  LANDSCAPE_8x1: "8:1",
  ULTRAWIDE_21x9: "21:9",
} as const;
export type ImageConfigAspectRatio = (typeof ImageConfigAspectRatio)[keyof typeof ImageConfigAspectRatio];

export const ImageConfigImageSize = {
  SIZE_512: "512",
  SIZE_1K: "1K",
  SIZE_2K: "2K",
  SIZE_4K: "4K",
} as const;
export type ImageConfigImageSize = (typeof ImageConfigImageSize)[keyof typeof ImageConfigImageSize];

export const ActivityHandling = {
  INTERRUPT: "START_OF_ACTIVITY_INTERRUPTS",
  NO_INTERRUPT: "NO_INTERRUPTION",
} as const;
export type ActivityHandling = (typeof ActivityHandling)[keyof typeof ActivityHandling];

export const TurnCoverage = {
  ONLY_ACTIVITY: "TURN_INCLUDES_ONLY_ACTIVITY",
  ALL_INPUT: "TURN_INCLUDES_ALL_INPUT",
  AUDIO_ACTIVITY_AND_ALL_VIDEO: "TURN_INCLUDES_AUDIO_ACTIVITY_AND_ALL_VIDEO",
} as const;
export type TurnCoverage = (typeof TurnCoverage)[keyof typeof TurnCoverage];

export const Sensitivity = {
  LOW: "SENSITIVITY_LOW",
  HIGH: "SENSITIVITY_HIGH",
} as const;
export type Sensitivity = (typeof Sensitivity)[keyof typeof Sensitivity];

export const LiveResponseType = {
  SERVER_CONTENT: "serverContent",
  TOOL_CALL: "toolCall",
  TOOL_CALL_CANCELLATION: "toolCallCancellation",
  GOING_AWAY_NOTICE: "goingAwayNotice",
  SESSION_RESUMPTION_UPDATE: "sessionResumptionUpdate",
} as const;
export type LiveResponseType = (typeof LiveResponseType)[keyof typeof LiveResponseType];

export const SchemaType = {
  STRING: "string",
  NUMBER: "number",
  INTEGER: "integer",
  BOOLEAN: "boolean",
  ARRAY: "array",
  OBJECT: "object",
} as const;
export type SchemaType = (typeof SchemaType)[keyof typeof SchemaType];

export const ServerErrorKind = {
  INVALID_API_KEY: "invalid-api-key",
  UNSUPPORTED_USER_LOCATION: "unsupported-user-location",
  SERVICE_API_NOT_ENABLED: "service-api-not-enabled",
  QUOTA_EXCEEDED: "quota-exceeded",
  SERVER_ERROR: "server-error",
} as const;
export type ServerErrorKind = (typeof ServerErrorKind)[keyof typeof ServerErrorKind];
