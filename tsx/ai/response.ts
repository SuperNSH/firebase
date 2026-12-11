import { log } from "../core";
import {
  assignPartType,
  type Content,
  type FunctionCall,
  type InlineDataPart,
  type Part,
  type PartInput,
} from "./content";
import type {
  BlockReason,
  HarmCategory,
  HarmProbability,
  Modality,
  URLRetrievalStatus,
} from "./enums";
import { FinishReason, HarmSeverity } from "./enums";
import { AIError, AIErrorCode } from "./error";

export interface ModalityTokenCount {
  modality: Modality;
  tokenCount: number;
}

export interface UsageMetadata {
  promptTokenCount: number;
  candidatesTokenCount: number;
  totalTokenCount: number;
  thoughtsTokenCount?: number;
  toolUsePromptTokenCount?: number;
  cachedContentTokenCount?: number;
  promptTokensDetails?: ModalityTokenCount[];
  candidatesTokensDetails?: ModalityTokenCount[];
  toolUsePromptTokensDetails?: ModalityTokenCount[];
  cacheTokensDetails?: ModalityTokenCount[];
}

export interface SafetyRating {
  category: HarmCategory;
  probability: HarmProbability;
  severity: HarmSeverity;
  probabilityScore: number;
  severityScore: number;
  blocked: boolean;
}

export interface PromptFeedback {
  blockReason?: BlockReason;
  safetyRatings: SafetyRating[];
  blockReasonMessage?: string;
}

export interface CitationDate {
  year: number;
  month: number;
  day: number;
}

export interface Citation {
  startIndex?: number;
  endIndex?: number;
  uri?: string;
  license?: string;
  title?: string;
  publicationDate?: CitationDate;
}

export interface CitationMetadata {
  citations: Citation[];
}

export interface Segment {
  partIndex: number;
  startIndex: number;
  endIndex: number;
  text: string;
}

export interface WebGroundingChunk {
  uri?: string;
  title?: string;
  domain?: string;
}

export interface GoogleMapsGroundingChunk {
  uri?: string;
  title?: string;
  text?: string;
  placeId?: string;
}

export interface GroundingChunk {
  web?: WebGroundingChunk;
  maps?: GoogleMapsGroundingChunk;
}

export interface GroundingSupport {
  segment?: Segment;
  groundingChunkIndices?: number[];
}

export interface SearchEntrypoint {
  renderedContent?: string;
}

export interface GroundingMetadata {
  searchEntryPoint?: SearchEntrypoint;
  groundingChunks?: GroundingChunk[];
  groundingSupports?: GroundingSupport[];
  webSearchQueries?: string[];
  googleMapsWidgetContextToken?: string;
}

export interface URLMetadata {
  retrievedUrl?: string;
  urlRetrievalStatus?: URLRetrievalStatus;
}

export interface URLContextMetadata {
  urlMetadata?: URLMetadata[];
}

export interface GenerateContentCandidate {
  index: number;
  content: Content;
  finishReason?: FinishReason;
  finishMessage?: string;
  safetyRatings?: SafetyRating[];
  citationMetadata?: CitationMetadata;
  groundingMetadata?: GroundingMetadata;
  urlContextMetadata?: URLContextMetadata;
}

export interface GenerateContentResponse {
  candidates?: GenerateContentCandidate[];
  promptFeedback?: PromptFeedback;
  usageMetadata?: UsageMetadata;
}

export interface EnhancedGenerateContentResponse extends GenerateContentResponse {
  text(): string;
  thoughtSummary(): string | undefined;
  inlineDataParts(): InlineDataPart[] | undefined;
  functionCalls(): FunctionCall[] | undefined;
}

export interface GenerateContentResult {
  response: EnhancedGenerateContentResponse;
}

export interface GenerateContentStreamResult {
  stream: AsyncGenerator<EnhancedGenerateContentResponse>;
  response: Promise<EnhancedGenerateContentResponse>;
}

export interface CountTokensResponse {
  totalTokens: number;
  promptTokensDetails?: ModalityTokenCount[];
}

function isBlocked(candidate: GenerateContentCandidate): boolean {
  return candidate.finishReason === FinishReason.RECITATION || candidate.finishReason === FinishReason.SAFETY;
}

export function blockMessage(response: GenerateContentResponse): string | null {
  const candidate = response.candidates?.[0];
  if (candidate) {
    if (!isBlocked(candidate)) return null;
    const why = candidate.finishMessage ? `: ${candidate.finishMessage}` : "";
    return `the candidate was blocked due to ${candidate.finishReason}${why}`;
  }
  const feedback = response.promptFeedback;
  if (!feedback) return null;
  const reason = feedback.blockReason ? ` due to ${feedback.blockReason}` : "";
  const why = feedback.blockReasonMessage ? `: ${feedback.blockReasonMessage}` : "";
  return `the response was blocked${reason}${why}`;
}

function firstParts(response: GenerateContentResponse): Part[] {
  const blocked = blockMessage(response);
  if (blocked) throw new AIError(AIErrorCode.RESPONSE_ERROR, blocked, { response });
  const count = response.candidates?.length ?? 0;
  if (count > 1) log("warn", "firebase-ai", `the response has ${count} candidates; only the first one is read`);
  return response.candidates?.[0]?.content?.parts ?? [];
}

function textOf(response: GenerateContentResponse, thought: boolean): string {
  return firstParts(response)
    .map((part) => (part.type === "text" && Boolean(part.thought) === thought ? part.text : ""))
    .join("");
}

function orUndefined<T>(items: T[]): T[] | undefined {
  return items.length > 0 ? items : undefined;
}

export function enhanceResponse(response: GenerateContentResponse): EnhancedGenerateContentResponse {
  const { candidates, ...rest } = response;
  const plain: GenerateContentResponse = candidates ? { ...rest, candidates: candidates.map(typedCandidate) } : rest;
  return {
    ...plain,
    text: () => textOf(plain, false),
    thoughtSummary: () => textOf(plain, true) || undefined,
    inlineDataParts: () => orUndefined(firstParts(plain).flatMap((part) => (part.type === "inlineData" ? [part] : []))),
    functionCalls: () =>
      orUndefined(firstParts(plain).flatMap((part) => (part.type === "functionCall" ? [part.functionCall] : []))),
  };
}

function typedCandidate(candidate: GenerateContentCandidate, position: number): GenerateContentCandidate {
  const index = candidate.index ?? position;
  const content = candidate.content;
  return content?.parts
    ? { ...candidate, index, content: { ...content, parts: content.parts.map(assignPartType) } }
    : { ...candidate, index };
}

type WireRating = Omit<SafetyRating, "severity" | "probabilityScore" | "severityScore"> & Partial<SafetyRating>;

interface GoogleAIResponse extends Omit<GenerateContentResponse, "candidates" | "promptFeedback"> {
  candidates?: (Omit<GenerateContentCandidate, "citationMetadata" | "safetyRatings"> & {
    citationMetadata?: { citationSources?: Citation[]; citations?: Citation[] };
    safetyRatings?: WireRating[];
  })[];
  promptFeedback?: Omit<PromptFeedback, "safetyRatings"> & { safetyRatings?: WireRating[] };
}

function ratingOf(rating: WireRating): SafetyRating {
  return {
    ...rating,
    severity: rating.severity ?? HarmSeverity.HARM_SEVERITY_UNSUPPORTED,
    probabilityScore: rating.probabilityScore ?? 0,
    severityScore: rating.severityScore ?? 0,
  };
}

export function mapGoogleAIResponse(response: GoogleAIResponse): GenerateContentResponse {
  const { candidates, promptFeedback, usageMetadata } = response;
  return {
    ...(candidates && {
      candidates: candidates.map(({ citationMetadata, safetyRatings, ...candidate }) => {
        if (candidate.content?.parts?.some((part) => "videoMetadata" in part)) {
          throw new AIError(AIErrorCode.UNSUPPORTED, "the Gemini Developer API does not support videoMetadata");
        }
        return {
          ...candidate,
          ...(safetyRatings && { safetyRatings: safetyRatings.map(ratingOf) }),
          ...(citationMetadata && {
            citationMetadata: { citations: citationMetadata.citationSources ?? citationMetadata.citations ?? [] },
          }),
        };
      }),
    }),
    ...(promptFeedback && {
      promptFeedback: { ...promptFeedback, safetyRatings: (promptFeedback.safetyRatings ?? []).map(ratingOf) },
    }),
    ...(usageMetadata && { usageMetadata }),
  };
}

function isEmpty(value: object | undefined): boolean {
  return !value || Object.keys(value).length === 0;
}

function mergeCandidate(
  into: GenerateContentCandidate | undefined,
  from: GenerateContentCandidate,
): GenerateContentCandidate {
  const { content, urlContextMetadata, ...rest } = from;
  const known = Object.fromEntries(Object.entries(rest).filter(([, value]) => value !== undefined));
  const merged = { ...into, ...known } as GenerateContentCandidate;
  if (urlContextMetadata && !isEmpty(urlContextMetadata)) merged.urlContextMetadata = urlContextMetadata;
  if (content?.parts) {
    const parts = content.parts.map(typedPart).filter((part) => part.type !== "text" || part.text !== "");
    merged.content = {
      role: into?.content?.role ?? content.role ?? "model",
      parts: [...(into?.content?.parts ?? []), ...parts],
    };
  }
  return merged;
}

function typedPart(part: PartInput): Part {
  const typed = assignPartType(part);
  if (!typed.type) throw new AIError(AIErrorCode.INVALID_CONTENT, "the service sent a part that holds nothing");
  return typed;
}

export function aggregateResponses(responses: GenerateContentResponse[]): GenerateContentResponse {
  const candidates = new Map<number, GenerateContentCandidate>();
  const result: GenerateContentResponse = {};
  for (const response of responses) {
    if (response.promptFeedback) result.promptFeedback = response.promptFeedback;
    if (response.usageMetadata) result.usageMetadata = response.usageMetadata;
    for (const candidate of response.candidates ?? []) {
      const index = candidate.index ?? 0;
      candidates.set(index, mergeCandidate(candidates.get(index), { ...candidate, index }));
    }
  }
  if (candidates.size > 0) {
    result.candidates = [...candidates.entries()].sort(([a], [b]) => a - b).map(([, candidate]) => candidate);
  }
  return result;
}
