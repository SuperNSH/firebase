import { FirebaseError, WIRE_CODES } from "../core";
import { ServerErrorKind } from "./enums";
import type { GenerateContentResponse } from "./response";

export const AIErrorCode = {
  ERROR: WIRE_CODES.ai.error,
  REQUEST_ERROR: WIRE_CODES.ai.requestError,
  RESPONSE_ERROR: WIRE_CODES.ai.responseError,
  FETCH_ERROR: WIRE_CODES.ai.fetchError,
  SESSION_CLOSED: WIRE_CODES.ai.sessionClosed,
  INVALID_CONTENT: WIRE_CODES.ai.invalidContent,
  API_NOT_ENABLED: WIRE_CODES.ai.apiNotEnabled,
  INVALID_SCHEMA: WIRE_CODES.ai.invalidSchema,
  NO_API_KEY: WIRE_CODES.ai.noApiKey,
  NO_APP_ID: WIRE_CODES.ai.noAppId,
  NO_MODEL: WIRE_CODES.ai.noModel,
  NO_PROJECT_ID: WIRE_CODES.ai.noProjectId,
  PARSE_FAILED: WIRE_CODES.ai.parseFailed,
  UNSUPPORTED: WIRE_CODES.ai.unsupported,
} as const;
export type AIErrorCode = (typeof AIErrorCode)[keyof typeof AIErrorCode];

export interface ErrorDetails {
  "@type"?: string;
  reason?: string;
  domain?: string;
  metadata?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface CustomErrorData {
  status?: number;
  kind?: ServerErrorKind;
  errorDetails?: ErrorDetails[];
  response?: GenerateContentResponse;
}

export class AIError extends FirebaseError {
  readonly customErrorData: CustomErrorData | undefined;

  constructor(code: AIErrorCode, message: string, customErrorData?: CustomErrorData) {
    super(code, message, undefined, customErrorData);
    this.name = "AIError";
    this.customErrorData = customErrorData;
  }
}

interface ServerError {
  message?: unknown;
  status?: unknown;
  details?: unknown;
}

function kindOf(message: string, status: unknown, details: ErrorDetails[]): ServerErrorKind {
  if (details.some((detail) => detail.reason === "API_KEY_INVALID")) return ServerErrorKind.INVALID_API_KEY;
  if (message === "User location is not supported for the API use.") return ServerErrorKind.UNSUPPORTED_USER_LOCATION;
  if (message.toLowerCase().includes("quota")) return ServerErrorKind.QUOTA_EXCEEDED;
  const disabled = details.some(
    (detail) =>
      detail.reason === "SERVICE_DISABLED" ||
      (status === "PERMISSION_DENIED" && detail.metadata?.service === "firebasevertexai.googleapis.com"),
  );
  return disabled ? ServerErrorKind.SERVICE_API_NOT_ENABLED : ServerErrorKind.SERVER_ERROR;
}

export function serverError(status: number | undefined, body: unknown): AIError {
  const error: ServerError = (body as { error?: ServerError } | null | undefined)?.error ?? {};
  const message = typeof error.message === "string" ? error.message : "";
  const errorDetails = Array.isArray(error.details) ? (error.details as ErrorDetails[]) : [];
  const kind = kindOf(message, error.status, errorDetails);
  const data: CustomErrorData = { status, kind, errorDetails };
  if (kind === ServerErrorKind.SERVICE_API_NOT_ENABLED) {
    return new AIError(
      AIErrorCode.API_NOT_ENABLED,
      "the Firebase AI API (firebasevertexai.googleapis.com) is not enabled in this Firebase project: choose Get started under AI Logic in the Firebase console, then wait a few minutes",
      data,
    );
  }
  const where = status === undefined ? "the service failed" : `the service answered ${status}`;
  return new AIError(AIErrorCode.FETCH_ERROR, message ? `${where}: ${message}` : where, data);
}
