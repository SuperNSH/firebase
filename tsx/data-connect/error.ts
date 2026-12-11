import { FirebaseError, toFirebaseError } from "../core/error";

export const DataConnectErrorCode = {
  unavailable: "core/unavailable",
  unauthorized: "data-connect/unauthorized",
  cacheMiss: "data-connect/cache-miss",
  codecFailed: "data-connect/codec-failed",
  partialError: "data-connect/partial-error",
  invalidArgument: "data-connect/invalid-argument",
  other: "data-connect/other",
} as const;

export type DataConnectErrorCode = (typeof DataConnectErrorCode)[keyof typeof DataConnectErrorCode];

export class DataConnectError extends FirebaseError {
  constructor(code: string, message: string, details?: unknown) {
    super(code, message, undefined, details);
    this.name = "DataConnectError";
  }
}

export type DataConnectFieldPathSegment = string;
export type DataConnectListIndexPathSegment = number;

export interface DataConnectOperationFailureResponseErrorInfo {
  message: string;
  path: (DataConnectFieldPathSegment | DataConnectListIndexPathSegment)[];
}

export interface DataConnectOperationFailureResponse<Data = unknown> {
  errors: DataConnectOperationFailureResponseErrorInfo[];
  rawData: unknown;
  data: Data | null;
}

export class DataConnectOperationError<Data = unknown> extends DataConnectError {
  constructor(readonly response: DataConnectOperationFailureResponse<Data>) {
    super(DataConnectErrorCode.partialError, "the operation failed, at least in part", response);
    this.name = "DataConnectOperationError";
  }
}

export function errorInfo(error: unknown): DataConnectOperationFailureResponseErrorInfo {
  const { message, path } = (error ?? {}) as { message?: unknown; path?: unknown };
  const isSegment = (segment: unknown) => typeof segment === "string" || Number.isInteger(segment);
  return {
    message: typeof message === "string" ? message : "unknown error",
    path: Array.isArray(path) ? (path.filter(isSegment) as (string | number)[]) : [],
  };
}

export function codecError(thrown: unknown, what: string): FirebaseError {
  if (thrown instanceof FirebaseError) return thrown;
  const name = thrown instanceof Error ? thrown.name : typeof thrown;
  return new DataConnectError(DataConnectErrorCode.codecFailed, `${what}: ${name}`);
}

export function isUnauthorized(thrown: unknown): boolean {
  return toFirebaseError(thrown).code === DataConnectErrorCode.unauthorized;
}
