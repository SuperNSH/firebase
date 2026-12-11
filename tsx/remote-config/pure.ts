import { CODES, FirebaseError, log, toFirebaseError, withDeadline } from "../core";
import type { FirebaseApp } from "../core";
import { StorageStore } from "../installations";
import type { KeyValueStore } from "../installations";
import { RC_CODES } from "./codes";
import { UpdateStream } from "./realtime";
import { DEFAULT_NAMESPACE, fetchOverRest, type FetchReply, type FetchRequest } from "./rest";
import { backoff, decodeState, emptyState, encodeState, stateKey, type ConfigState } from "./state";
import { parseRemoteConfigTemplate } from "./template";
import type {
  ConfigUpdateObserver,
  CustomSignals,
  FetchAndActivateResult,
  FetchResponse,
  RemoteConfigClient,
  RemoteConfigDefaults,
  RemoteConfigInfo,
  RemoteConfigLogLevel,
  RemoteConfigParts,
  RemoteConfigSettings,
  RemoteConfigStatus,
  RemoteConfigTransport,
  Unsubscribe,
} from "./types";
import { own, RemoteConfigValue, STATIC_VALUE } from "./value";
import {
  DEFAULT_SETTINGS,
  mergeSettings,
  mergeSignals,
  validateDefaults,
  validateExpiration,
  validateKey,
  validateSignals,
} from "./validate";

const THROTTLE_INTERVAL_MS = 1_000;
const THROTTLING_STATUSES = [429, 500, 502, 503, 504];

type Source = (request: FetchRequest) => Promise<FetchReply>;

async function fetchTemplate(transport: RemoteConfigTransport): Promise<FetchReply> {
  const { resolvedValues, version } = parseRemoteConfigTemplate(await transport.fetchTemplate());
  const response: FetchResponse = {
    status: 200,
    eTag: JSON.stringify(resolvedValues),
    config: { ...resolvedValues },
    templateVersion: Number(version?.versionNumber) || 0,
  };
  return { response, retryAfterMs: 0 };
}

function statusError(status: number): FirebaseError {
  const code =
    status === 429 ? RC_CODES.throttled : status === 403 ? RC_CODES.forbidden : RC_CODES.fetchFailed;
  return new FirebaseError(code, `the Remote Config service replied with HTTP status ${status}`);
}

export class RemoteConfig implements RemoteConfigClient {
  readonly app: FirebaseApp | null;
  private readonly source: Source | null;
  private readonly store: KeyValueStore | null;
  private readonly key: string;
  private readonly appId: string;
  private readonly ready: Promise<void>;
  private readonly updates: UpdateStream | null = null;
  private state: ConfigState = emptyState();
  private defaults: RemoteConfigDefaults = {};
  private config: RemoteConfigSettings;
  private attemptedAtMs: number | null = null;
  private saving: Promise<void> = Promise.resolve();
  private logLevel: RemoteConfigLogLevel = "error";

  constructor(transport: RemoteConfigTransport | null, parts: RemoteConfigParts = {}) {
    const namespace = parts.templateId ?? DEFAULT_NAMESPACE;
    const app = parts.app ?? null;
    this.app = app;
    this.appId = app?.options.appId ?? "";
    this.key = stateKey(app?.name ?? "", namespace);
    this.config = transport ? { ...DEFAULT_SETTINGS, minimumFetchIntervalMillis: 0 } : { ...DEFAULT_SETTINGS };
    if (transport) {
      this.source = () => fetchTemplate(transport);
      this.store = null;
    } else if (app) {
      this.source = (request) => fetchOverRest(app, namespace, request);
      this.store = parts.store ?? new StorageStore();
      this.updates = this.updateStream(app, namespace);
    } else {
      this.source = null;
      this.store = null;
    }
    this.ready = parts.initialFetchResponse ? Promise.resolve() : this.load();
    if (parts.initialFetchResponse) this.start(parts.initialFetchResponse);
  }

  get lastFetchStatus(): RemoteConfigStatus {
    return this.state.status;
  }

  get lastFetchTimeMs(): number | null {
    return this.attemptedAtMs ?? this.state.fetchTimeMs;
  }

  get fetchTimeMillis(): number {
    return this.state.fetchTimeMs ?? -1;
  }

  get settings(): RemoteConfigSettings {
    return { ...this.config };
  }

  set settings(settings: RemoteConfigSettings) {
    this.config = mergeSettings(this.config, settings);
  }

  get defaultConfig(): RemoteConfigDefaults {
    return { ...this.defaults };
  }

  set defaultConfig(defaults: RemoteConfigDefaults) {
    validateDefaults(defaults);
    this.defaults = { ...defaults };
  }

  async setConfigSettings(settings: Partial<RemoteConfigSettings>): Promise<void> {
    this.config = mergeSettings(this.config, settings);
  }

  async setDefaults(defaults: RemoteConfigDefaults): Promise<void> {
    this.defaultConfig = defaults;
  }

  async getDefaults(): Promise<RemoteConfigDefaults> {
    return this.defaultConfig;
  }

  async setDefaultsFromResource(_resourceName: string): Promise<void> {
    throw new FirebaseError(CODES.unavailable, "defaults come from a resource only through the native SDK");
  }

  ensureInitialized(): Promise<void> {
    return this.ready;
  }

  async info(): Promise<RemoteConfigInfo> {
    await this.ready;
    return { lastFetchStatus: this.lastFetchStatus, fetchTimeMillis: this.fetchTimeMillis };
  }

  current(key: string): RemoteConfigValue {
    const remote = own(this.state.active, key);
    if (remote !== undefined) return new RemoteConfigValue(String(remote), "remote");
    const fallback = own(this.defaults, key);
    return fallback === undefined ? STATIC_VALUE : new RemoteConfigValue(String(fallback), "default");
  }

  currentAll(): Record<string, RemoteConfigValue> {
    const keys = Object.keys({ ...this.defaults, ...this.state.active });
    return Object.fromEntries(keys.map((key) => [key, this.current(key)]));
  }

  async getValue(key: string): Promise<RemoteConfigValue> {
    validateKey(key);
    await this.ready;
    return this.current(key);
  }

  async getAll(): Promise<Record<string, RemoteConfigValue>> {
    await this.ready;
    return this.currentAll();
  }

  async get(key: string): Promise<string | null> {
    const value = await this.getValue(key);
    return value.getSource() === "static" ? null : value.asString();
  }

  async getString(key: string): Promise<string> {
    return (await this.getValue(key)).asString();
  }

  async getBoolean(key: string): Promise<boolean> {
    return (await this.getValue(key)).asBoolean();
  }

  async getNumber(key: string): Promise<number> {
    return (await this.getValue(key)).asNumber();
  }

  async fetch(expirationSeconds?: number): Promise<void> {
    validateExpiration(expirationSeconds);
    await this.ready;
    await this.refresh(
      expirationSeconds === undefined ? this.config.minimumFetchIntervalMillis : expirationSeconds * 1000,
    );
  }

  async activate(): Promise<boolean> {
    await this.ready;
    const { fetched, activeEtag } = this.state;
    if (!fetched?.config || !fetched.eTag || fetched.eTag === activeEtag) return false;
    this.state.active = { ...fetched.config };
    this.state.activeEtag = fetched.eTag;
    this.state.activeVersion = fetched.templateVersion ?? 0;
    this.save();
    return true;
  }

  async fetchAndActivate(): Promise<FetchAndActivateResult> {
    await this.fetch();
    const activated = await this.activate();
    return { activated, lastFetchStatus: this.lastFetchStatus };
  }

  async setCustomSignals(signals: CustomSignals): Promise<void> {
    validateSignals(signals);
    await this.ready;
    this.state.signals = mergeSignals(this.state.signals, signals);
    this.save();
  }

  async reset(): Promise<void> {
    await this.ready;
    this.state = emptyState();
    this.defaults = {};
    this.config = { ...DEFAULT_SETTINGS };
    this.attemptedAtMs = null;
    this.save();
  }

  onConfigUpdate(observer: ConfigUpdateObserver): Unsubscribe {
    if (this.updates) return this.updates.add(observer);
    let active = true;
    queueMicrotask(() => {
      if (active) observer.error(new FirebaseError(RC_CODES.unavailable, "this client has no app to hear updates for"));
    });
    return () => {
      active = false;
    };
  }

  setLogLevel(level: RemoteConfigLogLevel): void {
    this.logLevel = level;
  }

  private updateStream(app: FirebaseApp, namespace: string): UpdateStream {
    const updates = new UpdateStream({
      app,
      namespace,
      ready: () => this.ready,
      knownVersion: () => this.state.fetched?.templateVersion ?? this.state.activeVersion,
      activeEtag: () => this.state.activeEtag,
      activeConfig: () => this.state.active ?? {},
      lastResponse: () => this.state.fetched,
      fetchNow: () => this.refresh(0),
      realtimeBackoff: () => this.state.realtime,
      setRealtimeBackoff: (value) => {
        this.state.realtime = value;
        this.save();
      },
      debug: (message) => this.debug(message),
    });
    app.onDelete(() => updates.close());
    return updates;
  }

  private start(response: FetchResponse): void {
    this.state = {
      ...emptyState(),
      status: "success",
      fetchTimeMs: Date.now(),
      fetched: response,
      active: { ...response.config },
      activeEtag: response.eTag ?? null,
      activeVersion: response.templateVersion ?? 0,
    };
    this.save();
  }

  private async load(): Promise<void> {
    if (!this.store) return;
    try {
      const text = await this.store.get(this.key);
      const state = text === null ? null : decodeState(this.appId, text);
      if (state) this.state = state;
    } catch {
      log("warn", "remote-config", "the stored config could not be read");
    }
  }

  private save(): void {
    const { store } = this;
    if (!store) return;
    const text = encodeState(this.appId, this.state);
    this.saving = this.saving
      .then(() => store.set(this.key, text))
      .catch(() => log("warn", "remote-config", "the config could not be stored; it ends with this run"));
  }

  private debug(message: string): void {
    if (this.logLevel === "debug") log("debug", "remote-config", message);
  }

  private freshResponse(maxAgeMs: number): FetchResponse | null {
    const { fetched, fetchTimeMs } = this.state;
    if (fetched === null || fetchTimeMs === null) return null;
    const age = Date.now() - fetchTimeMs;
    return age >= 0 && age < maxAgeMs ? fetched : null;
  }

  private async refresh(maxAgeMs: number): Promise<FetchResponse> {
    const { source } = this;
    if (!source) {
      throw new FirebaseError(RC_CODES.unavailable, "this client has neither an app nor a transport to fetch with");
    }
    const fresh = this.freshResponse(maxAgeMs);
    if (fresh) {
      this.debug("the fetched config is recent enough; nothing was fetched");
      this.state.status = "success";
      return fresh;
    }
    const { fetchTimeoutMillis } = this.config;
    try {
      this.refuseWhileThrottled();
      const { eTag = null } = this.state.fetched ?? {};
      const { signals } = this.state;
      const reply = await withDeadline("the Remote Config fetch", fetchTimeoutMillis, undefined, (signal) =>
        source({ eTag, signals, signal }),
      );
      this.accept(reply);
      return reply.response;
    } catch (error) {
      throw this.refuse(error);
    }
  }

  private refuseWhileThrottled(): void {
    const { throttle } = this.state;
    if (throttle && Date.now() < throttle.endMs) {
      throw new FirebaseError(
        RC_CODES.throttled,
        `the service asked to wait; fetch again after ${throttle.endMs}`,
        undefined,
        { throttleEndTimeMillis: throttle.endMs },
      );
    }
  }

  private accept({ response, retryAfterMs }: FetchReply): void {
    const now = Date.now();
    if (response.status !== 200 && response.status !== 304) {
      if (THROTTLING_STATUSES.includes(response.status)) {
        const throttle = backoff(this.state.throttle?.failures ?? 0, THROTTLE_INTERVAL_MS, now);
        this.state.throttle = { ...throttle, endMs: Math.max(throttle.endMs, now + retryAfterMs) };
      }
      throw statusError(response.status);
    }
    this.state.throttle = null;
    this.state.status = "success";
    this.state.fetchTimeMs = now;
    this.attemptedAtMs = now;
    if (response.status === 200) this.state.fetched = response;
    this.save();
  }

  private refuse(thrown: unknown): FirebaseError {
    const failure = toFirebaseError(thrown);
    const error =
      failure.code === CODES.timeout
        ? new FirebaseError(RC_CODES.fetchTimeout, "the Remote Config service did not answer in time")
        : failure;
    this.state.status = error.code === RC_CODES.throttled ? "throttled" : "failure";
    this.attemptedAtMs = Date.now();
    this.save();
    return error;
  }
}
