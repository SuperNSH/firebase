import type { FirebaseApp } from "../core/app";
import { withDeadline } from "../core/deadline";
import { FirebaseError, toFirebaseError } from "../core/error";
import { isRetryStatus, TransientError, withRetry } from "./retry";
import { describeStatus, UNKNOWN } from "./wire";

export type TokenProvider = () => string | null;

export interface RetryTimes {
  upload: number;
  download: number;
  operation: number;
}

export interface StorageRequest {
  kind: keyof RetryTimes;
  url: string;
  path: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string | Uint8Array | Blob;
  signal?: AbortSignal;
  acceptStatus?: number;
}

export interface StorageResponse {
  status: number;
  headers: Headers;
  bytes: Uint8Array;
}

const TRANSFER_TIMEOUT_MS = 600_000;
const OPERATION_TIMEOUT_MS = 120_000;

export function textOf(response: StorageResponse): string {
  return new TextDecoder().decode(response.bytes);
}

export function jsonOf(response: StorageResponse): unknown {
  try {
    return JSON.parse(textOf(response));
  } catch {
    throw new FirebaseError(UNKNOWN, "the response is not JSON");
  }
}

export class StorageTransport {
  readonly retryTimes: RetryTimes = { upload: 600_000, download: 600_000, operation: 120_000 };
  auth: TokenProvider | null = null;
  private readonly app: FirebaseApp;

  constructor(app: FirebaseApp) {
    this.app = app;
  }

  authHeader(): Record<string, string> {
    const token = this.auth?.();
    return token ? { Authorization: `Firebase ${token}` } : {};
  }

  request(request: StorageRequest): Promise<StorageResponse> {
    return withRetry(
      () => this.retryTimes[request.kind],
      request.signal,
      () => this.attempt(request),
    );
  }

  async attempt(request: StorageRequest): Promise<StorageResponse> {
    const headers = { ...(await this.headers()), ...request.headers };
    const { url, method = "GET", body, path } = request;
    const timeoutMs = request.kind === "operation" ? OPERATION_TIMEOUT_MS : TRANSFER_TIMEOUT_MS;
    const response = await withDeadline("the request", timeoutMs, request.signal, async (signal) => {
      const response = await fetch(url, { method, headers, body, signal });
      return { status: response.status, headers: response.headers, bytes: new Uint8Array(await response.arrayBuffer()) };
    }).catch((thrown) => {
      throw toFirebaseError(thrown);
    });
    const { status } = response;
    if ((status >= 200 && status < 300) || status === request.acceptStatus) return response;
    const { code, message } = describeStatus(status, path, textOf(response));
    throw isRetryStatus(status) ? new TransientError(code, message) : new FirebaseError(code, message);
  }

  private async headers(): Promise<Record<string, string>> {
    const headers = await this.app.requestHeaders(this.auth ? {} : { auth: "Firebase" });
    return { ...headers, "X-Firebase-GMPID": this.app.options.appId, ...this.authHeader() };
  }
}
