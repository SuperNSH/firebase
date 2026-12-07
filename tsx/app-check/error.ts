import { FirebaseError } from "../core";

export const APP_CHECK_CODES = {
  invalidArgument: "app-check/invalid-argument",
  needsAttestation: "app-check/needs-attestation",
  invalidDebugToken: "app-check/invalid-debug-token",
  exchangeFailed: "app-check/exchange-failed",
  invalidResponse: "app-check/invalid-response",
} as const;

export function replyError(status: number, text: string): FirebaseError {
  let detail: string | null = null;
  try {
    const body = JSON.parse(text) as { error?: { message?: unknown } };
    if (typeof body?.error?.message === "string") detail = body.error.message;
  } catch {
  }
  const shown = detail ?? "the server gave no error message";
  const [code, why] =
    status >= 400 && status <= 403
      ? ([APP_CHECK_CODES.invalidDebugToken, "the exchange refused the debug token"] as const)
      : ([APP_CHECK_CODES.exchangeFailed, "the exchange failed"] as const);
  return new FirebaseError(code, `${why} (HTTP ${status}: ${shown})`);
}

export function needsAttestation(): FirebaseError {
  return new FirebaseError(
    APP_CHECK_CODES.needsAttestation,
    "the pure tier has no device attestor (DeviceCheck/App Attest on iOS, Play Integrity on " +
      "Android): call getToken with debug:true and a debug token registered in the Firebase console",
  );
}

export function invalidResponse(message: string): FirebaseError {
  return new FirebaseError(APP_CHECK_CODES.invalidResponse, message);
}
