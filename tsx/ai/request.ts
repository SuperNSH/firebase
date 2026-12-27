import { appInfo, platform } from "nsh";
import { type FirebaseApp, joinUrl, requestText, toFirebaseError, withDeadline } from "../core";
import type { Backend } from "./backend";
import { AIError, AIErrorCode, serverError } from "./error";
import type { SingleRequestOptions } from "./requests";

const DEFAULT_TIMEOUT_MS = 180_000;

export interface ApiSettings {
  app: FirebaseApp;
  backend: Backend;
  useLimitedUseAppCheckTokens: boolean;
}

export interface ModelCall {
  resource: string;
  task: string;
  body: object;
  options: SingleRequestOptions;
}

export function requireOptions({ options }: FirebaseApp): void {
  if (!options.apiKey) throw new AIError(AIErrorCode.NO_API_KEY, "the Firebase options have no apiKey");
  if (!options.projectId) throw new AIError(AIErrorCode.NO_PROJECT_ID, "the Firebase options have no projectId");
  if (!options.appId) throw new AIError(AIErrorCode.NO_APP_ID, "the Firebase options have no appId");
}

export async function identityHeaders(api: ApiSettings): Promise<Record<string, string>> {
  const { app } = api;
  const headers = await app.requestHeaders({
    auth: "Firebase",
    limitedUseAppCheck: api.useLimitedUseAppCheckTokens,
  });
  if (app.automaticDataCollectionEnabled) {
    headers["X-Firebase-Appid"] = app.options.appId;
    const { version } = appInfo();
    if (version && platform.os !== "web") headers["X-Firebase-AppVersion"] = version;
  }
  return headers;
}

async function prepare(api: ApiSettings, call: ModelCall, query: string) {
  const { options } = api.app;
  const base = call.options.baseUrl || api.app.serviceUrl("ai");
  const headers = await identityHeaders(api);
  return {
    url: joinUrl(base, `${api.backend.path(options.projectId)}/${call.resource}:${call.task}${query}`),
    request: {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json", "x-goog-api-key": options.apiKey },
      body: JSON.stringify(call.body),
    },
  };
}

export function timeoutOf({ timeout }: SingleRequestOptions): number {
  return timeout !== undefined && timeout > 0 ? timeout : DEFAULT_TIMEOUT_MS;
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

export function parseMessage(text: string): object {
  const message = parseJson(text);
  if (typeof message !== "object" || message === null) {
    throw new AIError(AIErrorCode.PARSE_FAILED, "the service sent a response that is not JSON");
  }
  if ("error" in message) throw serverError(undefined, message);
  return message;
}

export async function callModel(api: ApiSettings, call: ModelCall): Promise<object> {
  const { url, request } = await prepare(api, call, "");
  const response = await requestText(url, { ...request, timeoutMs: timeoutOf(call.options), signal: call.options.signal });
  if (!response.ok) throw serverError(response.status, parseJson(response.text));
  return parseMessage(response.text);
}

export async function streamModel(api: ApiSettings, call: ModelCall): Promise<AsyncGenerator<object>> {
  const { url, request } = await prepare(api, call, "?alt=sse");
  const timeoutMs = timeoutOf(call.options);
  const abort = new AbortController();
  const bounded = async <T>(what: string, work: () => Promise<T>): Promise<T> => {
    try {
      return await withDeadline(what, timeoutMs, call.options.signal, work);
    } catch (error) {
      abort.abort();
      throw toFirebaseError(error);
    }
  };
  const response = await bounded("the request", () => fetch(url, { ...request, signal: abort.signal }));
  if (!response.ok) {
    const text = await bounded("the response", () => response.text());
    throw serverError(response.status, parseJson(text));
  }
  const reader = response.body?.getReader();
  if (!reader) throw new AIError(AIErrorCode.RESPONSE_ERROR, "the service sent no response stream");
  return sseMessages(
    () => bounded("the response stream", () => reader.read()),
    () => abort.abort(),
  );
}

type ReadChunk = () => Promise<{ done: boolean; value?: Uint8Array }>;

async function* sseMessages(read: ReadChunk, stop: () => void): AsyncGenerator<object> {
  const decoder = new TextDecoder();
  let text = "";
  try {
    for (;;) {
      const { done, value } = await read();
      text += done ? "\n\n" : decoder.decode(value, { stream: true });
      const events = text.split(/\r\n\r\n|\n\n|\r\r/);
      text = events.pop() ?? "";
      for (const event of events) {
        const message = eventMessage(event);
        if (message) yield message;
      }
      if (done) return;
    }
  } finally {
    stop();
  }
}

function eventMessage(event: string): object | null {
  const lines = event.split(/\r\n|\n|\r/).filter((line) => line !== "" && !/^(event|id|retry)?:/.test(line));
  if (lines.length === 0) return null;
  const data = lines.filter((line) => line.startsWith("data:")).map((line) => line.slice("data:".length));
  return parseMessage(data.join("\n"));
}
