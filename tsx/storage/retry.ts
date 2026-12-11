import { CODES, FirebaseError } from "../core/error";
import { CANCELED, RETRY_LIMIT_EXCEEDED, UNKNOWN } from "./wire";

const FIRST_DELAY_MS = 1000;
const LONGEST_DELAY_MS = 64_000;

export class TransientError extends FirebaseError {}

export function storageError(thrown: unknown): FirebaseError {
  if (thrown instanceof FirebaseError) return thrown;
  return new FirebaseError(UNKNOWN, thrown instanceof Error ? thrown.message : "the operation failed");
}

export function isRetryStatus(status: number): boolean {
  return status === 408 || status === 429 || (status >= 500 && status < 600);
}

export function isTransient(error: FirebaseError): boolean {
  return error instanceof TransientError || error.code === CODES.network || error.code === CODES.timeout;
}

function sleep(delayMs: number, signal: AbortSignal | undefined): Promise<void> {
  return new Promise((resolve, reject) => {
    const cancel = () => {
      clearTimeout(timer);
      reject(new FirebaseError(CANCELED, "the wait before a retry was canceled"));
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", cancel);
      resolve();
    }, delayMs);
    if (signal?.aborted) cancel();
    else signal?.addEventListener("abort", cancel);
  });
}

export class Backoff {
  private failingSince: number | null = null;
  private delayMs = FIRST_DELAY_MS;

  reset(): void {
    this.failingSince = null;
    this.delayMs = FIRST_DELAY_MS;
  }

  async afterFailure(error: FirebaseError, limitMs: number, signal?: AbortSignal): Promise<void> {
    const now = Date.now();
    this.failingSince ??= now;
    const delayMs = this.delayMs + Math.random() * FIRST_DELAY_MS;
    if (now - this.failingSince + delayMs > limitMs) {
      throw new FirebaseError(RETRY_LIMIT_EXCEEDED, "the time to retry ran out", error.code);
    }
    this.delayMs = Math.min(this.delayMs * 2, LONGEST_DELAY_MS);
    await sleep(delayMs, signal);
  }
}

export async function withRetry<T>(
  limitMs: () => number,
  signal: AbortSignal | undefined,
  work: () => Promise<T>,
): Promise<T> {
  const backoff = new Backoff();
  for (;;) {
    try {
      return await work();
    } catch (thrown) {
      const error = storageError(thrown);
      if (!isTransient(error)) throw error;
      await backoff.afterFailure(error, limitMs(), signal);
    }
  }
}
