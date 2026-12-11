import { getApp, type FirebaseApp } from "../core/app";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import type { FirebaseTier } from "../core/tier";
import {
  DEFAULT_FLUSH_INTERVAL_MS,
  DEFAULT_MAX_BATCH_SIZE,
  DEFAULT_MAX_QUEUE_SIZE,
  DEFAULT_MAX_RETRIES,
  DEFAULT_RETRY_BASE_MS,
  DEFAULT_RETRY_MAX_MS,
  type AnalyticsConfig,
  type AnalyticsEvent,
  type AnalyticsKeyValueStorage,
  type Batch,
  type Consent,
  type ConsentStatus,
  type ResolvedAnalyticsConfig,
  type Transport,
} from "./types";
import { CollectorTransport, MeasurementProtocolTransport } from "./transport";
import { validateEventName, validateParams, validateUserProperty } from "./validate";

export const NATIVE_LOG_EVENT = "firebase.analytics.logEvent";
export const NATIVE_SET_USER_PROPERTY = "firebase.analytics.setUserProperty";
export const NATIVE_SET_USER_ID = "firebase.analytics.setUserId";
export const NATIVE_LOG_SCREEN_VIEW = "firebase.analytics.logScreenView";
export const NATIVE_SET_CONSENT = "firebase.analytics.setConsent";
export const NATIVE_SET_DEBUG_VIEW = "firebase.analytics.setDebugViewEnabled";

export const CLIENT_ID_KEY = "nsh.firebase.analytics.client_id";

export class InMemoryKeyValueStorage implements AnalyticsKeyValueStorage {
  private map = new Map<string, string>();

  get(key: string): string | null {
    return this.map.get(key) ?? null;
  }

  set(key: string, value: string): void {
    this.map.set(key, value);
  }
}

function transportOf(config: AnalyticsConfig): Transport | undefined {
  if (config.transport) return config.transport;
  if (config.mp) {
    const { apiSecret, measurementId, baseUrl } = config.mp;
    return new MeasurementProtocolTransport(apiSecret, measurementId, baseUrl);
  }
  return config.collector ? new CollectorTransport(config.collector.endpoint) : undefined;
}

function resolveConfig(config: AnalyticsConfig, transport: Transport): ResolvedAnalyticsConfig {
  const resolved: ResolvedAnalyticsConfig = {
    transport,
    forcePure: config.forcePure ?? false,
    flushIntervalMs: config.flushIntervalMs ?? DEFAULT_FLUSH_INTERVAL_MS,
    maxBatchSize: config.maxBatchSize ?? DEFAULT_MAX_BATCH_SIZE,
    maxQueueSize: config.maxQueueSize ?? DEFAULT_MAX_QUEUE_SIZE,
    retryBaseMs: config.retryBaseMs ?? DEFAULT_RETRY_BASE_MS,
    retryMaxMs: config.retryMaxMs ?? DEFAULT_RETRY_MAX_MS,
    maxRetries: config.maxRetries ?? DEFAULT_MAX_RETRIES,
  };
  if (resolved.maxBatchSize < 1 || resolved.maxBatchSize > 25) {
    throw new FirebaseError(
      CODES.invalidArgument,
      "maxBatchSize must be between 1 and 25 (the Measurement Protocol's per-request limit)",
    );
  }
  if (resolved.maxQueueSize < resolved.maxBatchSize) {
    throw new FirebaseError(
      CODES.invalidArgument,
      "maxQueueSize must hold at least one batch",
    );
  }
  return resolved;
}

function randomClientId(): string {
  const hex = Array.from({ length: 16 }, () =>
    Math.floor(Math.random() * 256).toString(16).padStart(2, "0"),
  ).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}

export function ensureClientId(storage: AnalyticsKeyValueStorage): string {
  const existing = storage.get(CLIENT_ID_KEY);
  if (existing) return existing;
  const id = randomClientId();
  storage.set(CLIENT_ID_KEY, id);
  return id;
}

export interface Analytics {
  logEvent(name: string, params?: Record<string, string | number | boolean>): void;
  setUserProperty(key: string, value: string | number | boolean): void;
  setUserId(userId: string | null): void;
  logScreenView(screenName: string, screenClass?: string): void;
  setConsent(consent: Consent): void;
  setDebugViewEnabled(enabled: boolean): void;
}

export class NativeAnalytics implements Analytics {
  constructor(private readonly tier: FirebaseTier) {}

  logEvent(name: string, params?: Record<string, string | number | boolean>): void {
    validateEventName(name);
    validateParams(params);
    this.tier.post(NATIVE_LOG_EVENT, { name, params: params ?? {} });
  }

  setUserProperty(key: string, value: string | number | boolean): void {
    validateUserProperty(key, value);
    this.tier.post(NATIVE_SET_USER_PROPERTY, { key, value });
  }

  setUserId(userId: string | null): void {
    this.tier.post(NATIVE_SET_USER_ID, { userId });
  }

  logScreenView(screenName: string, screenClass?: string): void {
    this.tier.post(NATIVE_LOG_SCREEN_VIEW, { screenName, screenClass: screenClass ?? null });
  }

  setConsent(consent: Consent): void {
    this.tier.post(NATIVE_SET_CONSENT, {
      analyticsStorage: consent.analyticsStorage,
      adStorage: consent.adStorage ?? null,
      adUserData: consent.adUserData ?? null,
      adPersonalization: consent.adPersonalization ?? null,
    });
  }

  setDebugViewEnabled(enabled: boolean): void {
    this.tier.post(NATIVE_SET_DEBUG_VIEW, { enabled });
  }
}

export const NEEDS_NATIVE_TIER_OR_TRANSPORT =
  "Firebase Analytics needs the native tier, or a transport, mp or collector passed to getAnalytics";

export class UnavailableAnalytics implements Analytics {
  private reject(): Promise<void> {
    const rejected = Promise.reject(
      new FirebaseError(
        CODES.unavailable,
        NEEDS_NATIVE_TIER_OR_TRANSPORT,
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
      ),
    );
    // why: callers fire and forget these, and NSH logs every rejection nobody handles.
    rejected.catch(() => {});
    return rejected;
  }

  logEvent(name: string, params?: Record<string, string | number | boolean>): Promise<void> {
    validateEventName(name);
    validateParams(params);
    return this.reject();
  }

  setUserProperty(key: string, value: string | number | boolean): Promise<void> {
    validateUserProperty(key, value);
    return this.reject();
  }

  setUserId(_userId: string | null): Promise<void> {
    return this.reject();
  }

  logScreenView(_screenName: string, _screenClass?: string): Promise<void> {
    return this.reject();
  }

  setConsent(_consent: Consent): Promise<void> {
    return this.reject();
  }

  setDebugViewEnabled(_enabled: boolean): Promise<void> {
    return this.reject();
  }
}

type Post = { name: string; data: unknown };

export class RecordingTransport implements Transport {
  readonly posts: Post[] = [];

  failNext = false;

  onSend: (() => void) | null = null;

  send(batch: Batch): Promise<void> {
    if (this.failNext) {
      this.failNext = false;
      return Promise.reject(new FirebaseError(CODES.network, "transport down"));
    }
    for (const event of batch.events) {
      this.posts.push({
        name: event.name,
        data: {
          clientId: batch.clientId,
          userId: batch.userId,
          userProperties: batch.userProperties,
          params: event.params,
          timestampMs: event.timestampMs,
        },
      });
    }
    this.onSend?.();
    return Promise.resolve();
  }
}

export class QueuedAnalytics implements Analytics {
  private queue: AnalyticsEvent[] = [];
  private inFlight: Batch | null = null;
  private attempt = 0;
  private nextSendAtMs: number;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private sending = false;
  private consentStatus: ConsentStatus = "granted";
  private adPersonalization: ConsentStatus | null = null;
  private userId: string | null = null;
  private userProperties: Record<string, { value: string | number | boolean }> = {};
  private droppedEvents = 0;
  readonly clientId: string;

  constructor(
    readonly app: FirebaseApp,
    private readonly config: ResolvedAnalyticsConfig,
    storage?: AnalyticsKeyValueStorage,
  ) {
    this.clientId = ensureClientId(storage ?? new InMemoryKeyValueStorage());
    this.nextSendAtMs = this.now() + this.config.flushIntervalMs;
  }

  private now(): number {
    return Date.now();
  }

  onSend: (() => void) | null = null;

  logEvent(name: string, params?: Record<string, string | number | boolean>): void {
    validateEventName(name);
    validateParams(params);
    if (this.consentStatus === "denied") {
      this.droppedEvents += 1;
      return;
    }
    if (this.queue.length >= this.config.maxQueueSize) {
      this.queue.shift();
      this.droppedEvents += 1;
    }
    this.queue.push({ name, params: params ?? {}, timestampMs: this.now() });
    if (this.queue.length >= this.config.maxBatchSize) {
      this.nextSendAtMs = this.now();
    }
    this.armTimer();
  }

  logScreenView(screenName: string, screenClass?: string): void {
    const params: Record<string, string> = { screen_name: screenName };
    if (screenClass !== undefined) params.screen_class = screenClass;
    this.logEvent("screen_view", params);
  }

  setUserProperty(key: string, value: string | number | boolean): void {
    validateUserProperty(key, value);
    this.userProperties[key] = { value };
  }

  setUserId(userId: string | null): void {
    this.userId = userId;
  }

  setConsent(consent: Consent): void {
    this.consentStatus = consent.analyticsStorage;
    this.adPersonalization = consent.adPersonalization ?? this.adPersonalization;
    this.armTimer();
  }

  setDebugViewEnabled(_enabled: boolean): void {}

  get pending(): number {
    return this.queue.length + (this.inFlight ? this.inFlight.events.length : 0);
  }

  get dropped(): number {
    return this.droppedEvents;
  }

  get consent(): ConsentStatus {
    return this.consentStatus;
  }

  async poll(nowMs: number = this.now()): Promise<void> {
    return this.pollInner(nowMs, false);
  }

  async flush(): Promise<void> {
    return this.pollInner(this.now(), true);
  }

  private async pollInner(nowMs: number, force: boolean): Promise<void> {
    if (this.sending) return;
    this.sending = true;
    try {
      const batch = this.takeAction(nowMs, force);
      if (!batch) return;
      try {
        await this.config.transport.send(batch);
        this.inFlight = null;
        this.attempt = 0;
        this.nextSendAtMs = nowMs + this.config.flushIntervalMs;
      } catch (error) {
        this.recordFailure(nowMs);
        throw error instanceof FirebaseError
          ? error
          : toFirebaseError(error);
      }
    } finally {
      this.sending = false;
      try {
        this.onSend?.();
      } finally {
        this.armTimer();
      }
    }
  }

  private takeAction(nowMs: number, force: boolean): Batch | null {
    if (this.consentStatus === "denied") return null;
    if (this.inFlight) {
      return nowMs >= this.nextSendAtMs ? this.inFlight : null;
    }
    const full = this.queue.length >= this.config.maxBatchSize;
    if (this.queue.length === 0 || !(force || full || nowMs >= this.nextSendAtMs)) {
      return null;
    }
    const batch: Batch = {
      clientId: this.clientId,
      userId: this.userId,
      userProperties: { ...this.userProperties },
      nonPersonalizedAds: this.adPersonalization === "denied",
      events: this.queue.splice(0, this.config.maxBatchSize),
    };
    this.inFlight = batch;
    return batch;
  }

  private recordFailure(nowMs: number): void {
    if (!this.inFlight) return;
    this.attempt += 1;
    if (this.attempt > this.config.maxRetries) {
      this.droppedEvents += this.inFlight.events.length;
      this.inFlight = null;
      this.attempt = 0;
      this.nextSendAtMs = nowMs + this.config.flushIntervalMs;
      return;
    }
    const backoff = Math.min(
      this.config.retryBaseMs * 2 ** (this.attempt - 1),
      this.config.retryMaxMs,
    );
    this.nextSendAtMs = nowMs + backoff;
  }

  private armTimer(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    if (this.consentStatus === "denied") return;
    if (this.queue.length === 0 && !this.inFlight) return;
    const delay =
      this.queue.length >= this.config.maxBatchSize
        ? 0
        : Math.max(0, this.nextSendAtMs - this.now());
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.poll().catch(() => {});
    }, delay);
  }
}

export function getAnalytics(
  app: FirebaseApp = getApp(),
  config: AnalyticsConfig = {},
): Analytics {
  const wantsPure =
    config.transport !== undefined ||
    config.mp !== undefined ||
    config.collector !== undefined ||
    config.forcePure === true;
  if (app.tier.kind === "native" && !wantsPure) {
    return new NativeAnalytics(app.tier);
  }
  const transport = transportOf(config);
  if (!transport) return new UnavailableAnalytics();
  return new QueuedAnalytics(app, resolveConfig(config, transport), config.storage);
}
