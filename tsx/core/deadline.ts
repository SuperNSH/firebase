import { CODES, FirebaseError } from "./error";

export interface CallOptions {
  timeoutMs?: number;
  signal?: AbortSignal;
}

export function withDeadline<T>(
  what: string,
  timeoutMs: number,
  signal: AbortSignal | undefined,
  work: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settle = (finish: () => void) => {
      if (timer !== undefined) clearTimeout(timer);
      signal?.removeEventListener("abort", cancel);
      finish();
    };
    const fail = (error: FirebaseError) => {
      settle(() => reject(error));
      controller.abort();
    };
    const cancel = () => fail(new FirebaseError(CODES.cancelled, `${what} was cancelled`));
    if (signal?.aborted) {
      cancel();
      return;
    }
    signal?.addEventListener("abort", cancel);
    if (timeoutMs > 0) {
      timer = setTimeout(
        () => fail(new FirebaseError(CODES.timeout, `${what} timed out after ${timeoutMs} ms`)),
        timeoutMs,
      );
    }
    work(controller.signal).then(
      (value) => settle(() => resolve(value)),
      (error) => settle(() => reject(error)),
    );
  });
}
