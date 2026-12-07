import { FirebaseError } from "../core/error";

export const DEFAULT_REGION = "us-central1";

export const FUNCTIONS_EMULATOR_PORT = 15001;

export const NATIVE_CALL = "firebase.functions.call";

export const OK = "functions/ok";
export const CANCELLED = "functions/cancelled";
export const UNKNOWN = "functions/unknown";
export const INVALID_ARGUMENT = "functions/invalid-argument";
export const DEADLINE_EXCEEDED = "functions/deadline-exceeded";
export const NOT_FOUND = "functions/not-found";
export const ALREADY_EXISTS = "functions/already-exists";
export const PERMISSION_DENIED = "functions/permission-denied";
export const UNAUTHENTICATED = "functions/unauthenticated";
export const RESOURCE_EXHAUSTED = "functions/resource-exhausted";
export const FAILED_PRECONDITION = "functions/failed-precondition";
export const ABORTED = "functions/aborted";
export const OUT_OF_RANGE = "functions/out-of-range";
export const UNIMPLEMENTED = "functions/unimplemented";
export const INTERNAL = "functions/internal";
export const UNAVAILABLE = "functions/unavailable";
export const DATA_LOSS = "functions/data-loss";

export interface FunctionsEmulatorEndpoint {
  host?: string;
  port: number;
}

export interface FunctionsConfig {
  region?: string;
  emulator?: FunctionsEmulatorEndpoint | null;
}

export function defaultFunctionsConfig(): Required<Pick<FunctionsConfig, "region">> &
  FunctionsConfig {
  return { region: DEFAULT_REGION, emulator: { port: FUNCTIONS_EMULATOR_PORT } };
}

export function callableUrl(
  config: FunctionsConfig,
  projectId: string,
  name: string,
): string {
  const region = config.region ?? DEFAULT_REGION;
  const emulator = config.emulator;
  if (emulator) {
    return `http://${emulator.host ?? "127.0.0.1"}:${emulator.port}/${projectId}/${region}/${name}`;
  }
  return `https://${region}-${projectId}.cloudfunctions.net/${name}`;
}

export class FunctionsError extends FirebaseError {
  readonly details: unknown;

  constructor(code: string, message: string, details?: unknown) {
    super(code, message);
    this.name = "FunctionsError";
    this.details = details ?? null;
  }
}

const CLIENT_BY_CANONICAL: Record<string, string> = {
  OK: "ok",
  CANCELLED: "cancelled",
  UNKNOWN: "unknown",
  INVALID_ARGUMENT: "invalid-argument",
  DEADLINE_EXCEEDED: "deadline-exceeded",
  NOT_FOUND: "not-found",
  ALREADY_EXISTS: "already-exists",
  PERMISSION_DENIED: "permission-denied",
  UNAUTHENTICATED: "unauthenticated",
  RESOURCE_EXHAUSTED: "resource-exhausted",
  FAILED_PRECONDITION: "failed-precondition",
  ABORTED: "aborted",
  OUT_OF_RANGE: "out-of-range",
  UNIMPLEMENTED: "unimplemented",
  INTERNAL: "internal",
  UNAVAILABLE: "unavailable",
  DATA_LOSS: "data-loss",
};

function clientCodeForStatus(status: number): string {
  if (status >= 200 && status < 300) return "ok";
  switch (status) {
    case 0:
    case 500:
      return "internal";
    case 400:
      return "invalid-argument";
    case 401:
      return "unauthenticated";
    case 403:
      return "permission-denied";
    case 404:
      return "not-found";
    case 409:
      return "aborted";
    case 429:
      return "resource-exhausted";
    case 499:
      return "cancelled";
    case 501:
      return "unimplemented";
    case 503:
      return "unavailable";
    case 504:
      return "deadline-exceeded";
    default:
      return "unknown";
  }
}

export function errorForResponse(status: number, body: unknown): FunctionsError | null {
  let code = clientCodeForStatus(status);
  let description = code;
  let details: unknown;
  const error = (body as { error?: unknown } | null)?.error;
  if (error && typeof error === "object") {
    const wire = error as { status?: unknown; message?: unknown; details?: unknown };
    const canonical = wire.status;
    if (typeof canonical === "string") {
      const mapped = CLIENT_BY_CANONICAL[canonical];
      if (!mapped) {
        return new FunctionsError(
          INTERNAL,
          `Unknown backend error status: ${canonical} [${status}]`,
        );
      }
      code = mapped;
      description = `Backend error status: ${canonical}`;
    }
    if (typeof wire.message === "string") {
      description = wire.message;
    }
    if (wire.details !== undefined) {
      details = wire.details;
    }
  }
  if (code === "ok") return null;
  return new FunctionsError(`functions/${code}`, `${description} [${status}]`, details);
}

export function resultFromResponse(status: number, text: string): unknown {
  let body: unknown = null;
  try {
    body = JSON.parse(text);
  } catch {
  }
  const error = errorForResponse(status, body);
  if (error) throw error;
  if (!body) {
    throw new FunctionsError(INTERNAL, "Response is not valid JSON object.");
  }
  if (typeof body === "object") {
    const record = body as Record<string, unknown>;
    if ("data" in record) return record.data;
    if ("result" in record) return record.result;
  }
  throw new FunctionsError(INTERNAL, "Response is missing data field.");
}
