import { redact } from "./redact";
import { WIRE_CODES } from "./wire.gen";

export const CODES = WIRE_CODES.core;

const CODED_PREFIX = "nshfb2:";

export class FirebaseError extends Error {
  readonly code: string;
  readonly nativeCode: string | null;
  readonly details: unknown;

  constructor(code: string, message: string, nativeCode?: string, details?: unknown) {
    const safe = redact(message);
    super(nativeCode ? `${code} (${nativeCode}): ${safe}` : `${code}: ${safe}`);
    this.name = "FirebaseError";
    this.code = code;
    this.nativeCode = nativeCode ?? null;
    this.details = details;
  }
}

const STABLE_BY_NATIVE: Record<string, string> = {
  ERR_ACCESS_DENIED: CODES.accessDenied,
  ERR_NSH_HOST_ERROR: CODES.hostError,
  ERR_FEATURE_UNAVAILABLE_ON_PLATFORM: CODES.unavailable,
  ERR_NSH_QUOTA_EXCEEDED: CODES.quotaExceeded,
  ETIMEDOUT: CODES.timeout,
};

const STABLE_BY_NAME: Record<string, string> = {
  AbortError: CODES.cancelled,
  TimeoutError: CODES.timeout,
};

function codedFailure(message: string): FirebaseError | null {
  const start = message.indexOf(CODED_PREFIX);
  if (start < 0) return null;
  try {
    const failure = JSON.parse(message.slice(start + CODED_PREFIX.length)) as {
      code?: unknown;
      message?: unknown;
      details?: unknown;
    } | null;
    if (typeof failure?.code !== "string") return null;
    const native = (failure.details as { nativeCode?: unknown } | null | undefined)?.nativeCode;
    return new FirebaseError(
      failure.code,
      typeof failure.message === "string" ? failure.message : "the native call failed",
      typeof native === "string" ? native : undefined,
      failure.details,
    );
  } catch {
    return null;
  }
}

export function toFirebaseError(thrown: unknown): FirebaseError {
  if (thrown instanceof FirebaseError) return thrown;
  const raw = thrown as { code?: unknown; name?: unknown; message?: unknown } | null | undefined;
  const code = typeof raw?.code === "string" ? raw.code : undefined;
  const message = typeof raw?.message === "string" ? raw.message : String(thrown);
  const coded = codedFailure(message);
  if (coded) return coded;
  if (code && /^[a-z-]+\/[a-z-]+$/.test(code)) return new FirebaseError(code, message);
  const stable = code ? STABLE_BY_NATIVE[code] : undefined;
  if (stable) return new FirebaseError(stable, message, code);
  const named = typeof raw?.name === "string" ? STABLE_BY_NAME[raw.name] : undefined;
  return new FirebaseError(named ?? CODES.network, message, code);
}
