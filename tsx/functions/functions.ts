import { type FirebaseApp, getApp } from "../core";
import { withDeadline } from "../core/deadline";
import { requestText } from "../core/http";
import { connectEmulator, type EmulatorOptions } from "../core/options";
import { encode } from "./serializer";
import { type HttpsCallableStreamResult, openStream } from "./stream";
import {
  callableError,
  callableUrl,
  DEFAULT_REGION,
  DEFAULT_TIMEOUT_MS,
  FUNCTIONS_EMULATOR_PORT,
  type FunctionsConfig,
  type FunctionsEmulatorEndpoint,
  keepsTokensPrivate,
  regionOrCustomDomain,
  resultFromResponse,
} from "./wire";

export type TokenProvider = () => string | null;

export type MessagingTokenProvider = () => Promise<string | null>;

export interface HttpsCallableOptions {
  timeout?: number;
  limitedUseAppCheckTokens?: boolean;
  signal?: AbortSignal;
}

export interface HttpsCallableStreamOptions {
  signal?: AbortSignal;
  limitedUseAppCheckTokens?: boolean;
}

export interface HttpsCallableResult<ResponseData = unknown> {
  readonly data: ResponseData;
}

export interface HttpsCallable<RequestData = unknown, ResponseData = unknown, StreamData = unknown> {
  (data?: RequestData | null): Promise<HttpsCallableResult<ResponseData>>;
  stream(
    data?: RequestData | null,
    options?: HttpsCallableStreamOptions,
  ): Promise<HttpsCallableStreamResult<ResponseData, StreamData>>;
}

export class Functions {
  allowInsecureTokenAttachment = false;
  private readonly config: FunctionsConfig;
  private auth: TokenProvider | null = null;
  private messagingToken: MessagingTokenProvider | null = null;

  constructor(
    readonly app: FirebaseApp,
    config?: FunctionsConfig,
  ) {
    this.config = { ...config };
  }

  get region(): string {
    return this.config.region ?? DEFAULT_REGION;
  }

  get customDomain(): string | null {
    return this.config.customDomain ?? null;
  }

  withAuth(auth: TokenProvider): Functions {
    this.auth = auth;
    return this;
  }

  withMessagingToken(provider: MessagingTokenProvider): Functions {
    this.messagingToken = provider;
    return this;
  }

  connectFunctionsEmulator(host?: string, port: number = FUNCTIONS_EMULATOR_PORT): void {
    const emulator: EmulatorOptions = { keepLoopback: this.app.options.emulator?.keepLoopback };
    connectEmulator({ ...this.app.options, emulator }, "functions", host === undefined ? { port } : { host, port });
    this.config.emulator = emulator.functions;
  }

  callableUrl(name: string): string {
    const emulator = this.config.emulator === undefined ? this.appEmulator() : this.config.emulator;
    return callableUrl({ ...this.config, emulator }, this.app.options.projectId, name);
  }

  httpsCallable(name: string, options?: HttpsCallableOptions): (data?: unknown) => Promise<unknown> {
    return (data) => this.call(name, data, options);
  }

  call(name: string, data?: unknown, options?: HttpsCallableOptions): Promise<unknown> {
    return this.callUrl(this.callableUrl(name), data, options);
  }

  async callUrl(url: string, data?: unknown, options: HttpsCallableOptions = {}): Promise<unknown> {
    try {
      return await withDeadline("the call", (options.timeout || DEFAULT_TIMEOUT_MS) + 20_000, undefined, async (signal) => {
        const body = JSON.stringify({ data: encode(data) });
        const headers = await this.headers(url, options);
        const response = await requestText(url, { method: "POST", headers, body, signal });
        return resultFromResponse(response.status, response.text);
      });
    } catch (error) {
      throw callableError(error);
    }
  }

  stream(name: string, data?: unknown, options?: HttpsCallableOptions): HttpsCallableStreamResult {
    return this.streamUrl(this.callableUrl(name), data, options);
  }

  streamUrl(url: string, data?: unknown, options: HttpsCallableOptions = {}): HttpsCallableStreamResult {
    return openStream({
      timeoutMs: options.timeout || DEFAULT_TIMEOUT_MS,
      signal: options.signal,
      open: async (signal) => {
        const body = JSON.stringify({ data: encode(data) });
        const headers = { ...(await this.headers(url, options)), Accept: "text/event-stream" };
        return fetch(url, { method: "POST", headers, body, signal });
      },
    });
  }

  private appEmulator(): FunctionsEmulatorEndpoint | null {
    const { emulator, projectId } = this.app.options;
    if (emulator?.functions) return emulator.functions;
    return projectId.startsWith("demo-") ? { port: FUNCTIONS_EMULATOR_PORT } : null;
  }

  private async headers(url: string, options: HttpsCallableOptions): Promise<Record<string, string>> {
    if (!this.allowInsecureTokenAttachment && !keepsTokensPrivate(url)) return { "Content-Type": "application/json" };
    const headers = await this.app.requestHeaders({
      auth: this.auth ? undefined : "Bearer",
      limitedUseAppCheck: options.limitedUseAppCheckTokens,
    });
    const token = this.auth?.();
    if (token) headers.Authorization = `Bearer ${token}`;
    const messagingToken = await this.messagingToken?.().catch(() => null);
    if (messagingToken) headers["Firebase-Instance-ID-Token"] = messagingToken;
    return { ...headers, "Content-Type": "application/json" };
  }
}

const instances = new WeakMap<FirebaseApp, Map<string, Functions>>();

export function getFunctions(app: FirebaseApp = getApp(), regionOrDomain?: string): Functions {
  const key = regionOrDomain ?? DEFAULT_REGION;
  const known = instances.get(app) ?? new Map<string, Functions>();
  instances.set(app, known);
  const functions = known.get(key) ?? new Functions(app, regionOrCustomDomain(regionOrDomain));
  known.set(key, functions);
  return functions;
}

export function connectFunctionsEmulator(functions: Functions, host: string, port: number): void {
  functions.connectFunctionsEmulator(host, port);
}

export function httpsCallable<RequestData = unknown, ResponseData = unknown, StreamData = unknown>(
  functions: Functions,
  name: string,
  options?: HttpsCallableOptions,
): HttpsCallable<RequestData, ResponseData, StreamData> {
  return callable(functions, () => functions.callableUrl(name), options);
}

export function httpsCallableFromUrl<RequestData = unknown, ResponseData = unknown, StreamData = unknown>(
  functions: Functions,
  url: string,
  options?: HttpsCallableOptions,
): HttpsCallable<RequestData, ResponseData, StreamData> {
  return callable(functions, () => url, options);
}

function callable<RequestData, ResponseData, StreamData>(
  functions: Functions,
  url: () => string,
  options: HttpsCallableOptions = {},
): HttpsCallable<RequestData, ResponseData, StreamData> {
  return Object.assign(
    async (data?: RequestData | null) => ({
      data: [await functions.callUrl(url(), data, options)] as ResponseData,
    }),
    {
      stream: async (data?: RequestData | null, streamOptions: HttpsCallableStreamOptions = {}) =>
        functions.streamUrl(url(), data, { ...options, ...streamOptions }) as HttpsCallableStreamResult<
          ResponseData,
          StreamData
        >,
    },
  );
}
