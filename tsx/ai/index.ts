import { type AI } from "./ai";
import { type LiveConnector, LiveGenerativeModel } from "./live";
import { GenerativeModel } from "./model";
import type { LiveModelParams, ModelParams, RequestOptions } from "./requests";
import { TemplateGenerativeModel } from "./template";

export { AI, AIModel, FirebaseAI, getAI } from "./ai";
export type { AIOptions, FirebaseAIOptions } from "./ai";
export { AgentPlatformBackend, Backend, GoogleAIBackend, VertexAIBackend } from "./backend";
export { ChatSession, ChatSessionBase, TemplateChatSession } from "./chat";
export type {
  CodeExecutionResult,
  CodeExecutionResultPart,
  Content,
  ContentInput,
  ExecutableCode,
  ExecutableCodePart,
  FileData,
  FileDataPart,
  FunctionCall,
  FunctionCallPart,
  FunctionResponse,
  FunctionResponsePart,
  GenerativeContentBlob,
  InlineDataPart,
  MessageInput,
  Part,
  PartInput,
  SpeechMetadata,
  SystemInstructionInput,
  TextPart,
  UnknownPart,
  VideoMetadata,
} from "./content";
export * from "./enums";
export { AIError, AIErrorCode } from "./error";
export type { CustomErrorData, ErrorDetails } from "./error";
export { LiveGenerativeModel, LiveSession } from "./live";
export type {
  LiveConnector,
  LiveServerContent,
  LiveServerGoingAwayNotice,
  LiveServerMessage,
  LiveServerToolCall,
  LiveServerToolCallCancellation,
  LiveSessionResumptionUpdate,
  LiveSocket,
  Transcription,
} from "./live";
export { FirebaseAIMimeTypes } from "./mime-types";
export { GenerativeModel } from "./model";
export type * from "./requests";
export type {
  Citation,
  CitationDate,
  CitationMetadata,
  CountTokensResponse,
  EnhancedGenerateContentResponse,
  GenerateContentCandidate,
  GenerateContentResponse,
  GenerateContentResult,
  GenerateContentStreamResult,
  GoogleMapsGroundingChunk,
  GroundingChunk,
  GroundingMetadata,
  GroundingSupport,
  ModalityTokenCount,
  PromptFeedback,
  SafetyRating,
  SearchEntrypoint,
  Segment,
  URLContextMetadata,
  URLMetadata,
  UsageMetadata,
  WebGroundingChunk,
} from "./response";
export {
  AnyOfSchema,
  ArraySchema,
  BooleanSchema,
  IntegerSchema,
  JSONSchema,
  NumberSchema,
  ObjectSchema,
  Schema,
  StringSchema,
} from "./schema";
export type { JSONSchemaParams, JSONSchemaRequest, ObjectSchemaRequest, SchemaParams, SchemaRequest, TypedSchema } from "./schema";
export { TemplateGenerativeModel } from "./template";

export function getGenerativeModel(ai: AI, params: ModelParams, requestOptions?: RequestOptions): GenerativeModel {
  return new GenerativeModel(ai, params, requestOptions);
}

export function getLiveGenerativeModel(
  ai: AI,
  params: LiveModelParams,
  connector?: LiveConnector,
): LiveGenerativeModel {
  return new LiveGenerativeModel(ai, params, connector);
}

export function getTemplateGenerativeModel(ai: AI, requestOptions?: RequestOptions): TemplateGenerativeModel {
  return new TemplateGenerativeModel(ai, requestOptions);
}
