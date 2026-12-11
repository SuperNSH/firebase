import { CODES, FirebaseError, WIRE_CODES } from "../core";

export const APP_CHECK_CODES = {
  invalidArgument: "app-check/invalid-argument",
  needsAttestation: "app-check/needs-attestation",
  invalidDebugToken: "app-check/invalid-debug-token",
  exchangeFailed: "app-check/exchange-failed",
  invalidResponse: "app-check/invalid-response",
  ...WIRE_CODES.appCheck,
} as const;

export function replyError(status: number, text: string, debug: boolean): FirebaseError {
  let detail: string | null = null;
  try {
    const body = JSON.parse(text) as { error?: { message?: unknown } };
    if (typeof body?.error?.message === "string") detail = body.error.message;
  } catch {
  }
  const shown = detail ?? "the server gave no error message";
  const [code, why] =
    debug && status >= 400 && status <= 403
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

export function emptyDebugToken(): FirebaseError {
  return invalidArgument(
    "the debug token is empty: register one in the Firebase console and pass it to the App Check options",
  );
}

export function invalidArgument(message: string): FirebaseError {
  return new FirebaseError(APP_CHECK_CODES.invalidArgument, message);
}

export function invalidResponse(message: string): FirebaseError {
  return new FirebaseError(APP_CHECK_CODES.invalidResponse, message);
}

export function notActivated(): FirebaseError {
  return new FirebaseError(APP_CHECK_CODES.providerNotReady, "App Check has no provider: call initializeAppCheck first");
}

export function unavailable(what: string): FirebaseError {
  return new FirebaseError(
    CODES.unavailable,
    `no native module or host answers ${what}`,
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export function providerFailure(thrown: unknown, what: string): FirebaseError {
  if (thrown instanceof FirebaseError) {
    if (/^(core|app-check)\//.test(thrown.code)) return thrown;
    return new FirebaseError(APP_CHECK_CODES.tokenError, `${what} gave no token`, thrown.code);
  }
  return new FirebaseError(APP_CHECK_CODES.tokenError, `${what} gave no token`);
}
