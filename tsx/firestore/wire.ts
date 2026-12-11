import { CODES, FirebaseError } from "../core/error";
import type { FirebaseResponse } from "../core/http";

export const EMULATOR_PORT = 18080;
export const EMULATOR_BASE = `http://127.0.0.1:${EMULATOR_PORT}`;
export const PRODUCTION_BASE = "https://firestore.googleapis.com";
export const DEFAULT_DATABASE = "(default)";

export const INVALID_RESPONSE = "firestore/invalid-response";
export const INVALID_DATA = "firestore/invalid-data";

export const CANCELLED = "firestore/cancelled";
export const UNKNOWN = "firestore/unknown";
export const INVALID_ARGUMENT_CODE = "firestore/invalid-argument";
export const DEADLINE_EXCEEDED = "firestore/deadline-exceeded";
export const NOT_FOUND = "firestore/not-found";
export const ALREADY_EXISTS = "firestore/already-exists";
export const PERMISSION_DENIED = "firestore/permission-denied";
export const UNAUTHENTICATED = "firestore/unauthenticated";
export const RESOURCE_EXHAUSTED = "firestore/resource-exhausted";
export const FAILED_PRECONDITION = "firestore/failed-precondition";
export const ABORTED = "firestore/aborted";
export const OUT_OF_RANGE = "firestore/out-of-range";
export const UNIMPLEMENTED = "firestore/unimplemented";
export const INTERNAL = "firestore/internal";
export const UNAVAILABLE = "firestore/unavailable";
export const DATA_LOSS = "firestore/data-loss";

export type WireObject = Record<string, unknown>;

export function invalidArgument(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

export function invalidResponse(message: string): FirebaseError {
  return new FirebaseError(INVALID_RESPONSE, message);
}

export function invalidData(message: string): FirebaseError {
  return new FirebaseError(INVALID_DATA, message);
}

export function failedPrecondition(message: string): FirebaseError {
  return new FirebaseError(FAILED_PRECONDITION, message);
}

export function isObject(value: unknown): value is WireObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function encodeSegment(text: string): string {
  return encodeURIComponent(text);
}

export function encodePath(segments: string[]): string {
  return segments.map(encodeSegment).join("/");
}

function splitPath(path: string, kind: "document" | "collection"): string[] {
  const segments = path.replace(/^\/+|\/+$/g, "").split("/");
  for (const segment of segments) {
    if (segment === "") {
      throw invalidArgument(`the path \`${path}\` has an empty segment`);
    }
    if (segment === "." || segment === "..") {
      throw invalidArgument(`the path \`${path}\` uses \`.\` or \`..\`; Firestore ids cannot`);
    }
  }
  const even = segments.length % 2 === 0;
  const fits = kind === "document" ? even : !even;
  if (!fits) {
    throw invalidArgument(
      kind === "document"
        ? `not a document path: \`${path}\` must name collection/document pairs (an even segment count)`
        : `not a collection path: \`${path}\` must name collections (an odd segment count)`,
    );
  }
  return segments;
}

export function splitDocPath(path: string): string[] {
  return splitPath(path, "document");
}

export function splitCollectionPath(path: string): string[] {
  return splitPath(path, "collection");
}

export function idFromName(name: string): string {
  const id = name.split("/").pop() ?? "";
  if (id === "") throw invalidResponse(`the document name \`${name}\` has no id`);
  return id;
}

export function pathFromName(name: unknown): string[] {
  const segments = typeof name === "string" ? name.split("/") : [];
  const path = segments.slice(5);
  if (path.length === 0 || path.length % 2 !== 0) {
    throw invalidResponse("the document answered without a name");
  }
  return path;
}

export function parseBody(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    throw invalidResponse("the server sent a body that is not JSON");
  }
}

export function parseStream(what: string, status: number, text: string): WireObject[] {
  const items = parseBody(text);
  if (!Array.isArray(items)) throw invalidResponse(`the ${what} response is not an array`);
  const failure = items.find((item) => isObject(item) && isObject(item.error));
  if (failure !== undefined) throw errorForResponse(status, JSON.stringify(failure));
  return items.filter(isObject);
}

const CANONICAL: Record<string, string> = {
  CANCELLED,
  UNKNOWN,
  INVALID_ARGUMENT: INVALID_ARGUMENT_CODE,
  DEADLINE_EXCEEDED,
  NOT_FOUND,
  ALREADY_EXISTS,
  PERMISSION_DENIED,
  UNAUTHENTICATED,
  RESOURCE_EXHAUSTED,
  FAILED_PRECONDITION,
  ABORTED,
  OUT_OF_RANGE,
  UNIMPLEMENTED,
  INTERNAL,
  UNAVAILABLE,
  DATA_LOSS,
};

const BY_STATUS: Record<number, string> = {
  400: INVALID_ARGUMENT_CODE,
  401: UNAUTHENTICATED,
  403: PERMISSION_DENIED,
  404: NOT_FOUND,
  409: ABORTED,
  429: RESOURCE_EXHAUSTED,
  499: CANCELLED,
  500: INTERNAL,
  501: UNIMPLEMENTED,
  503: UNAVAILABLE,
  504: DEADLINE_EXCEEDED,
};

function errorBody(text: string): WireObject {
  try {
    const parsed: unknown = JSON.parse(text);
    const items = Array.isArray(parsed) ? parsed : [parsed];
    for (const item of items) {
      if (isObject(item) && isObject(item.error)) return item.error;
    }
  } catch {
    return {};
  }
  return {};
}

export function errorForResponse(status: number, text: string): FirebaseError {
  const error = errorBody(text);
  const code =
    typeof error.status === "string" ? (CANONICAL[error.status] ?? UNKNOWN) : (BY_STATUS[status] ?? UNKNOWN);
  const message = typeof error.message === "string" ? error.message : "the server refused the request";
  return new FirebaseError(code, `${message} (${status})`);
}

export function ensureOk(response: FirebaseResponse): FirebaseResponse {
  if (response.ok) return response;
  throw errorForResponse(response.status, response.text);
}

export function isMissingDocument(response: FirebaseResponse): boolean {
  if (response.status !== 404) return false;
  const { message } = errorBody(response.text);
  return !(typeof message === "string" && /\bdatabase\b.* does not exist/i.test(message));
}
