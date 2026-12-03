import { FirebaseError } from "../core";

export const INSTALLATIONS_CODES = {
  missingAppConfig: "installations/missing-app-config-values",
  requestFailed: "installations/request-failed",
  internalError: "installations/internal-error",
  invalidResponse: "installations/invalid-response",
  registerInProgress: "installations/register-in-progress",
} as const;

export function replyError(requestName: string, status: number, body: string): FirebaseError {
  if (status >= 500) {
    return new FirebaseError(
      INSTALLATIONS_CODES.internalError,
      `the installations server failed (HTTP ${status})`,
    );
  }
  let parsed: string | null = null;
  try {
    const error = (JSON.parse(body) as { error?: unknown }).error;
    if (error !== null && typeof error === "object") {
      const record = error as { code?: unknown; message?: unknown; status?: unknown };
      if (typeof record.code === "number" && typeof record.message === "string") {
        const wireStatus = typeof record.status === "string" ? record.status : "";
        parsed = `${requestName} request failed with error "${record.code} ${wireStatus}: ${record.message}"`;
      }
    }
  } catch {
  }
  return new FirebaseError(
    INSTALLATIONS_CODES.requestFailed,
    parsed ?? `the server replied ${status} without an error message`,
  );
}
