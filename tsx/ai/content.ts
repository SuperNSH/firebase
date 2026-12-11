import type { Language, MediaResolution, Outcome, Role } from "./enums";
import { POSSIBLE_ROLES } from "./enums";
import { AIError, AIErrorCode } from "./error";

export interface Content {
  role: Role;
  parts: Part[];
}

export interface GenerativeContentBlob {
  mimeType: string;
  data: string;
  willContinue?: boolean;
}

export interface FileData {
  mimeType: string;
  fileUri: string;
}

export interface FunctionCall {
  id?: string;
  name: string;
  args: object;
}

export interface FunctionResponse {
  id?: string;
  name: string;
  response: object;
  parts?: Part[];
}

export interface ExecutableCode {
  language?: Language;
  code?: string;
}

export interface CodeExecutionResult {
  outcome?: Outcome;
  output?: string;
}

export interface VideoMetadata {
  startOffset: string;
  endOffset: string;
}

export interface SpeechMetadata {
  speaker?: string;
  style?: string;
}

interface PartBase {
  thought?: boolean;
  thoughtSignature?: string;
}

interface MediaPartBase extends PartBase {
  videoMetadata?: VideoMetadata;
  mediaResolution?: { level: MediaResolution };
}

export interface TextPart extends PartBase {
  type: "text";
  text: string;
  speechMetadata?: SpeechMetadata;
}

export interface InlineDataPart extends MediaPartBase {
  type: "inlineData";
  inlineData: GenerativeContentBlob;
}

export interface FileDataPart extends MediaPartBase {
  type: "fileData";
  fileData: FileData;
}

export interface FunctionCallPart extends PartBase {
  type: "functionCall";
  functionCall: FunctionCall;
}

export interface FunctionResponsePart extends PartBase {
  type: "functionResponse";
  functionResponse: FunctionResponse;
}

export interface ExecutableCodePart extends PartBase {
  type: "executableCode";
  executableCode: ExecutableCode;
}

export interface CodeExecutionResultPart extends PartBase {
  type: "codeExecutionResult";
  codeExecutionResult: CodeExecutionResult;
}

export type Part =
  | TextPart
  | InlineDataPart
  | FileDataPart
  | FunctionCallPart
  | FunctionResponsePart
  | ExecutableCodePart
  | CodeExecutionResultPart;

export interface UnknownPart extends MediaPartBase {
  text?: string;
  inlineData?: GenerativeContentBlob;
  fileData?: FileData;
  functionCall?: FunctionCall;
  functionResponse?: FunctionResponse;
  executableCode?: ExecutableCode;
  codeExecutionResult?: CodeExecutionResult;
  speechMetadata?: SpeechMetadata;
}

export type PartInput = Part | UnknownPart;

export interface ContentInput {
  role?: Role;
  parts: PartInput[];
}

export type MessageInput = string | Array<string | PartInput>;

export type SystemInstructionInput = string | PartInput | ContentInput;

const PART_TYPES = [
  "text",
  "inlineData",
  "fileData",
  "functionCall",
  "functionResponse",
  "executableCode",
  "codeExecutionResult",
] as const;

function partType(part: PartInput): Part["type"] | undefined {
  if ("type" in part && part.type) return part.type;
  return PART_TYPES.find((type) => (part as UnknownPart)[type] !== undefined);
}

export function assignPartType(part: PartInput): Part {
  const type = partType(part);
  return (type ? { ...part, type } : part) as Part;
}

export function assignContentType(content: ContentInput): Content {
  return { ...content, role: content.role ?? "user", parts: content.parts.map(assignPartType) };
}

export function wirePart(part: PartInput): object {
  const { type: _, ...wire } = part as UnknownPart & { type?: string };
  const response = wire.functionResponse;
  if (!response?.parts) return wire;
  return { ...wire, functionResponse: wireFunctionResponse(response) };
}

export function wireFunctionResponse(response: FunctionResponse): object {
  return response.parts ? { ...response, parts: response.parts.map(wirePart) } : response;
}

export function wireContent(content: ContentInput): object {
  return { ...content, parts: content.parts.map(wirePart) };
}

export function formatSystemInstruction(input: SystemInstructionInput | undefined): Content | undefined {
  if (input === undefined || input === null) return undefined;
  if (typeof input === "string") return { role: "system", parts: [{ type: "text", text: input }] };
  if ("parts" in input) return { ...assignContentType(input), role: input.role ?? "system" };
  return { role: "system", parts: [assignPartType(input)] };
}

export function formatNewContent(request: MessageInput): Content {
  const inputs = typeof request === "string" ? [request] : request;
  const parts = inputs.map((input) =>
    typeof input === "string" ? ({ type: "text", text: input } as const) : assignPartType(input),
  );
  if (parts.length === 0) {
    throw new AIError(AIErrorCode.INVALID_CONTENT, "no content is provided for the message");
  }
  const responses = parts.filter((part) => part.type === "functionResponse").length;
  if (responses > 0 && responses < parts.length) {
    throw new AIError(
      AIErrorCode.INVALID_CONTENT,
      "a message with a functionResponse part holds only functionResponse parts",
    );
  }
  return { role: responses > 0 ? "function" : "user", parts };
}

type HistoryField = "text" | "inlineData" | "functionCall" | "functionResponse" | "thought" | "thoughtSignature";

const HISTORY_FIELDS: HistoryField[] = [
  "text",
  "inlineData",
  "functionCall",
  "functionResponse",
  "thought",
  "thoughtSignature",
];

const FIELDS_OF_ROLE: Record<Role, HistoryField[]> = {
  user: ["text", "inlineData", "functionResponse"],
  function: ["functionResponse"],
  model: ["text", "functionCall", "thought", "thoughtSignature"],
  system: ["text"],
};

const ROLES_BEFORE: Record<Role, Role[]> = {
  user: ["model"],
  function: ["model"],
  model: ["user", "function"],
  system: [],
};

function hasField(part: PartInput, field: HistoryField): boolean {
  if (field === "thought" || field === "thoughtSignature") return Boolean(part[field]);
  return partType(part) === field;
}

function invalidHistory(message: string): AIError {
  return new AIError(AIErrorCode.INVALID_CONTENT, message);
}

export function validateChatHistory(history: ContentInput[]): void {
  let previous: Role | null = null;
  for (const { role, parts } of history) {
    if (!role || !POSSIBLE_ROLES.includes(role)) {
      throw invalidHistory(`each content has one of the roles ${POSSIBLE_ROLES.join(", ")}`);
    }
    if (previous === null && role !== "user") {
      throw invalidHistory(`the first content has the role 'user', not '${role}'`);
    }
    if (!Array.isArray(parts) || parts.length === 0) {
      throw invalidHistory("each content has at least one part");
    }
    const refused = HISTORY_FIELDS.find(
      (field) => !FIELDS_OF_ROLE[role].includes(field) && parts.some((part) => hasField(part, field)),
    );
    if (refused) throw invalidHistory(`a content with the role '${role}' cannot hold a '${refused}' part`);
    if (previous !== null && !ROLES_BEFORE[role].includes(previous)) {
      throw invalidHistory(`a content with the role '${role}' cannot follow one with the role '${previous}'`);
    }
    previous = role;
  }
}
