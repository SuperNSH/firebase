import type { Content, ContentInput, SystemInstructionInput } from "./content";
import type {
  ActivityHandling,
  FunctionCallingMode,
  HarmBlockMethod,
  HarmBlockThreshold,
  HarmCategory,
  ImageConfigAspectRatio,
  ImageConfigImageSize,
  InferenceMode,
  MediaResolution,
  ResponseModality,
  Sensitivity,
  ThinkingLevel,
  TurnCoverage,
} from "./enums";
import type { JSONSchema, JSONSchemaRequest, ObjectSchema, ObjectSchemaRequest, Schema, SchemaRequest } from "./schema";

export interface SafetySetting {
  category: HarmCategory;
  threshold: HarmBlockThreshold;
  method?: HarmBlockMethod;
}

export interface ThinkingConfig {
  thinkingBudget?: number;
  thinkingLevel?: ThinkingLevel;
  includeThoughts?: boolean;
}

export interface ImageConfig {
  aspectRatio?: ImageConfigAspectRatio;
  imageSize?: ImageConfigImageSize;
}

export interface PrebuiltVoiceConfig {
  voiceName?: string;
}

export interface VoiceConfig {
  prebuiltVoiceConfig?: PrebuiltVoiceConfig;
}

export interface SpeakerVoiceConfig {
  speaker: string;
  voiceConfig: VoiceConfig;
}

export interface MultiSpeakerVoiceConfig {
  speakerVoiceConfigs: SpeakerVoiceConfig[];
}

export interface SpeechConfig {
  voiceConfig?: VoiceConfig;
  multiSpeakerVoiceConfig?: MultiSpeakerVoiceConfig;
  languageCode?: string;
}

interface BaseGenerationConfig {
  maxOutputTokens?: number;
  temperature?: number;
  topP?: number;
  topK?: number;
  presencePenalty?: number;
  frequencyPenalty?: number;
  responseModalities?: ResponseModality[];
  mediaResolution?: MediaResolution;
  speechConfig?: SpeechConfig;
}

export interface GenerationConfig extends BaseGenerationConfig {
  candidateCount?: number;
  stopSequences?: string[];
  responseMimeType?: string;
  responseSchema?: Schema | SchemaRequest;
  responseJsonSchema?: JSONSchema | JSONSchemaRequest;
  thinkingConfig?: ThinkingConfig;
  imageConfig?: ImageConfig;
}

export interface AudioTranscriptionConfig {}

export interface SlidingWindow {
  targetTokens?: number;
}

export interface ContextWindowCompressionConfig {
  triggerTokens?: number;
  slidingWindow?: SlidingWindow;
}

export interface SessionResumptionConfig {
  handle?: string;
}

export interface ActivityDetectionConfig {
  startSensitivity?: Sensitivity;
  endSensitivity?: Sensitivity;
  prefixPaddingMs?: number;
  silenceDurationMs?: number;
  disabled?: boolean;
}

export interface RealtimeInputConfig {
  automaticActivityDetection?: ActivityDetectionConfig;
  activityHandling?: ActivityHandling;
  turnCoverage?: TurnCoverage;
}

export interface LiveGenerationConfig extends BaseGenerationConfig {
  inputAudioTranscription?: AudioTranscriptionConfig;
  outputAudioTranscription?: AudioTranscriptionConfig;
  contextWindowCompression?: ContextWindowCompressionConfig;
  realtimeInputConfig?: RealtimeInputConfig;
}

export interface LatLng {
  latitude?: number;
  longitude?: number;
}

export interface RetrievalConfig {
  latLng?: LatLng;
  languageCode?: string;
}

export interface FunctionCallingConfig {
  mode?: FunctionCallingMode;
  allowedFunctionNames?: string[];
}

export interface ToolConfig {
  functionCallingConfig?: FunctionCallingConfig;
  retrievalConfig?: RetrievalConfig;
}

// why: a typed callback could not declare its own argument type under strict function types.
export type FunctionReference = (args: any) => unknown;

export interface FunctionDeclaration {
  name: string;
  description: string;
  parameters?: ObjectSchema | ObjectSchemaRequest;
  parametersJsonSchema?: JSONSchema | JSONSchemaRequest;
  functionReference?: FunctionReference;
}

export interface FunctionDeclarationsTool {
  functionDeclarations?: FunctionDeclaration[];
}

export interface GoogleSearch {}

export interface GoogleSearchTool {
  googleSearch: GoogleSearch;
}

export interface GoogleMaps {}

export interface GoogleMapsTool {
  googleMaps: GoogleMaps;
}

export interface CodeExecutionTool {
  codeExecution: {};
}

export interface URLContext {}

export interface URLContextTool {
  urlContext: URLContext;
}

export type Tool = FunctionDeclarationsTool | GoogleSearchTool | GoogleMapsTool | CodeExecutionTool | URLContextTool;

export interface TemplateFunctionDeclaration {
  name: string;
  parameters?: JSONSchema | JSONSchemaRequest | ObjectSchema | ObjectSchemaRequest;
  functionReference?: FunctionReference;
}

export interface TemplateFunctionDeclarationsTool {
  functionDeclarations?: TemplateFunctionDeclaration[];
}

export type TemplateTool = TemplateFunctionDeclarationsTool;

export interface TemplateToolConfig {
  retrievalConfig?: RetrievalConfig;
}

export interface BaseParams {
  safetySettings?: SafetySetting[];
  generationConfig?: GenerationConfig;
}

export interface ModelParams extends BaseParams {
  mode?: InferenceMode;
  model: string;
  tools?: Tool[];
  toolConfig?: ToolConfig;
  systemInstruction?: SystemInstructionInput;
}

export interface LiveModelParams {
  model: string;
  generationConfig?: LiveGenerationConfig;
  tools?: Tool[];
  toolConfig?: ToolConfig;
  systemInstruction?: SystemInstructionInput;
}

export interface GenerateContentRequest extends BaseParams {
  contents: ContentInput[];
  tools?: Tool[];
  toolConfig?: ToolConfig;
  systemInstruction?: SystemInstructionInput;
}

export interface CountTokensRequest {
  contents: ContentInput[];
  systemInstruction?: SystemInstructionInput;
  tools?: Tool[];
  generationConfig?: GenerationConfig;
}

export interface StartChatParams extends BaseParams {
  history?: Content[];
  tools?: Tool[];
  toolConfig?: ToolConfig;
  systemInstruction?: SystemInstructionInput;
}

export interface TemplateRequest {
  templateId: string;
  templateVariables: Record<string, unknown>;
  toolConfig?: TemplateToolConfig;
}

export interface StartTemplateChatParams extends BaseParams {
  templateId: string;
  templateVariables: Record<string, unknown>;
  history?: Content[];
  tools?: TemplateTool[];
  toolConfig?: TemplateToolConfig;
  systemInstruction?: SystemInstructionInput;
}

export interface RequestOptions {
  timeout?: number;
  baseUrl?: string;
  maxSequentialFunctionCalls?: number;
}

export interface SingleRequestOptions extends RequestOptions {
  signal?: AbortSignal;
}
