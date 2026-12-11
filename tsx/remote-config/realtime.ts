import { CODES, FirebaseError, log, SDK_VERSION, toFirebaseError } from "../core";
import type { FirebaseApp } from "../core";
import { getInstallations } from "../installations";
import { RC_CODES } from "./codes";
import { googleHeaders, namespaceUrl } from "./rest";
import { backoff, changedKeys, type Backoff } from "./state";
import type { ConfigUpdateObserver, FetchResponse, Unsubscribe } from "./types";

const CONNECT_ATTEMPTS = 8;
const FETCH_ATTEMPTS = 3;
const RECONNECT_MS = 1_000;
const BACKOFF_INTERVAL_MS = 60_000;
const RETRYABLE_STATUSES = [408, 429, 502, 503, 504];
const FATAL_CODES: string[] = [CODES.accessDenied, CODES.appDeleted];

export interface UpdateSource {
  readonly app: FirebaseApp;
  readonly namespace: string;
  ready(): Promise<void>;
  knownVersion(): number;
  activeEtag(): string | null;
  activeConfig(): Record<string, string>;
  lastResponse(): FetchResponse | null;
  fetchNow(): Promise<FetchResponse>;
  realtimeBackoff(): Backoff | null;
  setRealtimeBackoff(value: Backoff | null): void;
  debug(message: string): void;
}

export function takeMessages(buffer: string): { messages: string[]; rest: string } {
  const messages: string[] = [];
  let rest = buffer;
  for (;;) {
    const start = rest.indexOf("{");
    if (start < 0) return { messages, rest: "" };
    const end = rest.indexOf("}", start);
    if (end < 0) return { messages, rest: rest.slice(start) };
    messages.push(rest.slice(start, end + 1));
    rest = rest.slice(end + 1);
  }
}

export function pause(ms: number, signal: AbortSignal): Promise<void> {
  if (ms <= 0 || signal.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal.addEventListener("abort", done);
  });
}

function streamError(message: string): FirebaseError {
  return new FirebaseError(RC_CODES.streamError, message);
}

export class UpdateStream {
  private readonly observers = new Set<{ observer: ConfigUpdateObserver }>();
  private connection: AbortController | null = null;

  constructor(private readonly source: UpdateSource) {}

  add(observer: ConfigUpdateObserver): Unsubscribe {
    const entry = { observer };
    this.observers.add(entry);
    if (this.connection === null) void this.run();
    return () => {
      this.observers.delete(entry);
      if (this.observers.size === 0) this.stop();
    };
  }

  close(): void {
    this.observers.clear();
    this.stop();
  }

  private stop(): void {
    this.connection?.abort();
    this.connection = null;
  }

  private async run(): Promise<void> {
    const connection = new AbortController();
    this.connection = connection;
    let failure: FirebaseError | null = null;
    try {
      await this.source.ready();
      await this.listen(connection.signal);
    } catch (error) {
      if (!connection.signal.aborted) failure = toFirebaseError(error);
    }
    connection.abort();
    if (this.connection === connection) this.connection = null;
    if (failure) this.fail(failure);
  }

  private async listen(signal: AbortSignal): Promise<void> {
    let attempts = CONNECT_ATTEMPTS;
    while (!signal.aborted) {
      await pause((this.source.realtimeBackoff()?.endMs ?? 0) - Date.now(), signal);
      if (signal.aborted) return;
      if (await this.connect(signal)) {
        attempts = CONNECT_ATTEMPTS;
        await pause(RECONNECT_MS, signal);
        continue;
      }
      if (signal.aborted) return;
      attempts -= 1;
      if (attempts === 0) throw streamError("the update stream could not connect");
      const failures = this.source.realtimeBackoff()?.failures ?? 0;
      this.source.debug(`the update stream failed to connect ${failures + 1} times`);
      this.source.setRealtimeBackoff(backoff(failures, BACKOFF_INTERVAL_MS, Date.now()));
    }
  }

  private async connect(signal: AbortSignal): Promise<boolean> {
    let response: Response;
    try {
      response = await this.open(signal);
    } catch (error) {
      const failure = toFirebaseError(error);
      if (FATAL_CODES.includes(failure.code)) throw streamError(failure.message);
      return false;
    }
    if (RETRYABLE_STATUSES.includes(response.status)) return false;
    if (!response.ok || !response.body) {
      throw streamError(`the update stream was refused with HTTP status ${response.status}`);
    }
    this.source.setRealtimeBackoff(null);
    await this.read(response.body.getReader(), signal);
    return true;
  }

  private async open(signal: AbortSignal): Promise<Response> {
    const { app, namespace } = this.source;
    const installations = getInstallations(app);
    const id = await installations.getId();
    const token = await installations.getToken();
    const headers = await googleHeaders(app);
    return fetch(namespaceUrl(app, "remoteConfigRealtime", namespace, "streamFetchInvalidations"), {
      method: "POST",
      headers: {
        ...headers,
        "X-Goog-Api-Key": app.options.apiKey,
        "X-Goog-Firebase-Installations-Auth": token,
        "If-None-Match": this.source.activeEtag() ?? "*",
      },
      body: JSON.stringify({
        project: app.options.projectId,
        namespace,
        lastKnownVersionNumber: this.source.knownVersion(),
        appId: app.options.appId,
        sdkVersion: SDK_VERSION,
        appInstanceId: id,
      }),
      signal,
    });
  }

  private async read(reader: ReadableStreamDefaultReader<Uint8Array>, signal: AbortSignal): Promise<void> {
    const decoder = new TextDecoder();
    let buffer = "";
    for (;;) {
      const part = await reader.read().catch(() => null);
      if (part === null || part.done || signal.aborted) return;
      const { messages, rest } = takeMessages(buffer + decoder.decode(part.value, { stream: true }));
      buffer = rest;
      for (const message of messages) await this.handle(message, signal);
    }
  }

  private async handle(text: string, signal: AbortSignal): Promise<void> {
    let message: Record<string, unknown>;
    try {
      message = JSON.parse(text);
    } catch {
      this.fail(new FirebaseError(RC_CODES.messageInvalid, "an update message is not JSON"));
      return;
    }
    if (message.featureDisabled === true) {
      throw new FirebaseError(RC_CODES.unavailable, "the Remote Config update service is unavailable");
    }
    const version = Number(message.latestTemplateVersionNumber);
    if (version > this.source.knownVersion()) await this.fetchVersion(version, signal);
    const retrySeconds = Number(message.retryIntervalSeconds);
    if (retrySeconds > 0) {
      this.source.setRealtimeBackoff({ endMs: Date.now() + retrySeconds * 1000, failures: 0 });
    }
  }

  private async fetchVersion(version: number, signal: AbortSignal): Promise<void> {
    for (let attempt = 0; attempt < FETCH_ATTEMPTS; attempt += 1) {
      await pause(Math.floor(Math.random() * 4) * 1000, signal);
      if (signal.aborted) return;
      const before = this.source.lastResponse();
      let response: FetchResponse;
      try {
        response = await this.source.fetchNow();
      } catch (error) {
        this.fail(new FirebaseError(RC_CODES.notFetched, `the update was not fetched: ${toFirebaseError(error).code}`));
        return;
      }
      if (signal.aborted || response.config === undefined) return;
      if ((response.templateVersion ?? 0) < version) continue;
      const keys = changedKeys(this.source.activeConfig(), before, response);
      if (keys.size > 0) this.tell((observer) => observer.next({ getUpdatedKeys: () => new Set(keys) }));
      return;
    }
    this.fail(new FirebaseError(RC_CODES.notFetched, "the service has not published the updated template yet"));
  }

  private fail(error: FirebaseError): void {
    this.tell((observer) => observer.error(error));
  }

  private tell(act: (observer: ConfigUpdateObserver) => void): void {
    for (const { observer } of [...this.observers]) {
      try {
        act(observer);
      } catch {
        log("error", "remote-config", "an onConfigUpdate observer threw");
      }
    }
  }
}
