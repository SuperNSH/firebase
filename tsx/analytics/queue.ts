import { effect, lifecycle } from "nsh";
import type { FirebaseApp } from "../core/app";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import { log } from "../core/log";
import { knownCapabilities, probeHost } from "../core/native";
import { type Analytics, handled, type NativeAnalytics, validateTimeout } from "./native";
import { type SavedSession, Session } from "./session";
import { CLIENT_ID_KEY, deviceStorage, randomClientId } from "./storage";
import type {
  AnalyticsEvent,
  AnalyticsStorage,
  Batch,
  Consent,
  ConsentStatus,
  EventParams,
  ResolvedAnalyticsConfig,
  Transport,
  UserPropertyValue,
} from "./types";
import { validateEventName, validateParams, validateUserProperty } from "./validate";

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

interface Saved {
  collectionEnabled: boolean | null;
  consent: Consent;
  userId: string | null;
  userProperties: Record<string, { value: UserPropertyValue }>;
  defaultParams: EventParams;
  session: SavedSession | null;
  events: AnalyticsEvent[];
}

interface EarlyCall {
  start: () => void;
  isEvent: boolean;
}

const STATE_KEY = "nsh.firebase.analytics.state";
const DEFAULT_APP = "[DEFAULT]";

const deviceQueues = new Set<string>();

const stateKeyOf = (app: FirebaseApp) => (app.name === DEFAULT_APP ? STATE_KEY : `${STATE_KEY}.${app.name}`);

export class QueuedAnalytics implements Analytics {
  onSend: (() => void) | null = null;

  private queue: AnalyticsEvent[] = [];
  private inFlight: Batch | null = null;
  private attempt = 0;
  private nextSendAtMs: number;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private sending = false;
  private droppedEvents = 0;
  private collectionEnabled: boolean | null = null;
  private consentChoice: Consent = { analyticsStorage: "granted" };
  private userId: string | null = null;
  private userProperties: Record<string, { value: UserPropertyValue }> = {};
  private defaultParams: EventParams = {};
  private session: Session;
  private debug = false;
  private id = randomClientId();
  private loaded = false;
  private stopped = false;
  private early: EarlyCall[] = [];
  private saveQueued = false;
  private writes: Promise<void> = Promise.resolve();
  private readonly stateKey: string;
  private readonly storage: AnalyticsStorage;
  private readonly restoresEvents: boolean;
  private readonly ready: Promise<void>;

  constructor(
    readonly app: FirebaseApp,
    private readonly config: ResolvedAnalyticsConfig,
    storage?: AnalyticsStorage,
    private readonly native: NativeAnalytics | null = null,
  ) {
    this.storage = storage ?? deviceStorage;
    this.stateKey = stateKeyOf(app);
    this.restoresEvents = storage !== undefined || !deviceQueues.has(this.stateKey);
    if (storage === undefined) deviceQueues.add(this.stateKey);
    this.session = new Session(this.now());
    this.nextSendAtMs = this.now() + this.config.flushIntervalMs;
    app.onDelete(() => this.stop());
    this.ready = this.load();
  }

  get clientId(): string {
    return this.id;
  }

  get pending(): number {
    const early = this.early.filter((call) => call.isEvent).length;
    return this.queue.length + (this.inFlight?.events.length ?? 0) + early;
  }

  get dropped(): number {
    return this.droppedEvents;
  }

  get consent(): ConsentStatus {
    return this.consentChoice.analyticsStorage;
  }

  logEvent(name: string, params: EventParams = {}): Promise<void> {
    validateEventName(name);
    validateParams(params);
    const timestampMs = this.now();
    return this.perform(
      (native) => native.logEvent(name, params),
      () => this.push(name, params, timestampMs),
      true,
    );
  }

  logScreenView(screenName: string, screenClass?: string, params: EventParams = {}): Promise<void> {
    validateParams(params);
    const timestampMs = this.now();
    const named: EventParams = { ...params, screen_name: screenName };
    if (screenClass !== undefined) named.screen_class = screenClass;
    return this.perform(
      (native) => native.logScreenView(screenName, screenClass, params),
      () => this.push("screen_view", named, timestampMs),
      true,
    );
  }

  setUserProperty(key: string, value: UserPropertyValue | null): Promise<void> {
    validateUserProperty(key, value);
    return this.perform(
      (native) => native.setUserProperty(key, value),
      () => {
        if (value === null) delete this.userProperties[key];
        else this.userProperties[key] = { value };
      },
    );
  }

  setUserId(userId: string | null): Promise<void> {
    return this.perform(
      (native) => native.setUserId(userId),
      () => {
        this.userId = userId;
      },
    );
  }

  setConsent(consent: Consent): Promise<void> {
    return this.perform(
      (native) => native.setConsent(consent),
      () => {
        this.consentChoice = { ...this.consentChoice, ...consent };
      },
    );
  }

  setDebugViewEnabled(enabled: boolean): Promise<void> {
    return this.perform(
      (native) => native.setDebugViewEnabled(enabled),
      () => {
        this.debug = enabled;
      },
    );
  }

  setAnalyticsCollectionEnabled(enabled: boolean): Promise<void> {
    return this.perform(
      (native) => native.setAnalyticsCollectionEnabled(enabled),
      () => {
        this.collectionEnabled = enabled;
      },
    );
  }

  setSessionTimeoutDuration(milliseconds: number): Promise<void> {
    validateTimeout(milliseconds);
    return this.perform(
      (native) => native.setSessionTimeoutDuration(milliseconds),
      () => {
        this.session.timeoutMs = milliseconds;
      },
    );
  }

  resetAnalyticsData(): Promise<void> {
    return this.perform(
      (native) => native.resetAnalyticsData(),
      () => this.reset(),
    );
  }

  setDefaultEventParameters(params: EventParams | null): Promise<void> {
    validateParams(params ?? undefined);
    return this.perform(
      (native) => native.setDefaultEventParameters(params),
      () => {
        this.defaultParams = { ...params };
      },
    );
  }

  getAppInstanceId(): Promise<string | null> {
    return this.perform(
      (native) => native.getAppInstanceId(),
      () => (this.consent === "denied" ? null : this.id),
    );
  }

  getSessionId(): Promise<number | null> {
    return this.perform(
      (native) => native.getSessionId(),
      () => this.session.id(this.now()),
    );
  }

  getGoogleAnalyticsClientId(): Promise<string> {
    return this.perform(
      (native) => native.getGoogleAnalyticsClientId(),
      () => this.id,
    );
  }

  async poll(nowMs: number = this.now()): Promise<void> {
    if (!this.loaded) await this.ready;
    return this.send(nowMs, false);
  }

  async flush(): Promise<void> {
    if (!this.loaded) await this.ready;
    return this.send(this.now(), true);
  }

  private now(): number {
    return Date.now();
  }

  private get blocked(): boolean {
    const collecting = this.collectionEnabled ?? this.app.automaticDataCollectionEnabled;
    return this.stopped || !collecting || this.consent === "denied";
  }

  private perform<T>(
    native: (analytics: NativeAnalytics) => Promise<T>,
    pure: () => T,
    isEvent = false,
  ): Promise<T> {
    const run = (): Promise<T> => {
      if (this.stopped) {
        return Promise.reject(new FirebaseError(CODES.appDeleted, `the app \`${this.app.name}\` was deleted`));
      }
      if (this.native && knownCapabilities()?.products.includes("analytics")) return native(this.native);
      const result = pure();
      this.save();
      this.armTimer();
      return Promise.resolve(result);
    };
    if (this.loaded) return handled(run());
    return handled(
      new Promise<T>((resolve) => {
        this.early.push({ start: () => resolve(run()), isEvent });
      }),
    );
  }

  private push(name: string, params: EventParams, timestampMs: number): void {
    if (this.blocked) {
      this.droppedEvents += 1;
      return;
    }
    if (this.queue.length >= this.config.maxQueueSize) {
      this.queue.shift();
      this.droppedEvents += 1;
    }
    const event: AnalyticsEvent = {
      name,
      params: { ...this.defaultParams, ...params },
      timestampMs,
      ...this.session.touch(timestampMs),
    };
    if (this.debug) event.debug = true;
    this.queue.push(event);
    if (this.queue.length >= this.config.maxBatchSize && !this.inFlight) {
      this.nextSendAtMs = this.now();
    }
  }

  private reset(): void {
    this.id = randomClientId();
    this.queue = [];
    this.inFlight = null;
    this.attempt = 0;
    this.userId = null;
    this.userProperties = {};
    this.defaultParams = {};
    const { timeoutMs } = this.session;
    this.session = new Session(this.now());
    this.session.timeoutMs = timeoutMs;
    this.write(CLIENT_ID_KEY, this.id);
  }

  private async load(): Promise<void> {
    try {
      const [id, saved] = await Promise.all([
        this.storage.get(CLIENT_ID_KEY),
        this.storage.get(this.stateKey),
        this.native ? probeHost() : null,
      ]);
      if (id) this.id = id;
      else this.write(CLIENT_ID_KEY, this.id);
      if (saved) this.restore(JSON.parse(saved) as Partial<Saved>);
    } catch {
      log("warn", "analytics", "the saved analytics state could not be read");
    }
    this.loaded = true;
    const early = this.early;
    this.early = [];
    for (const call of early) call.start();
    if (this.stopped) return;
    this.armTimer();
    this.followLifecycle();
  }

  private restore(saved: Partial<Saved>): void {
    this.collectionEnabled = saved.collectionEnabled ?? null;
    this.consentChoice = saved.consent ?? this.consentChoice;
    this.userId = saved.userId ?? null;
    this.userProperties = saved.userProperties ?? {};
    this.defaultParams = saved.defaultParams ?? {};
    if (saved.session) this.session.restore(saved.session);
    if (this.restoresEvents) this.queue = (saved.events ?? []).slice(-this.config.maxQueueSize);
  }

  private save(): void {
    if (this.saveQueued) return;
    this.saveQueued = true;
    void Promise.resolve().then(() => {
      this.saveQueued = false;
      const saved: Saved = {
        collectionEnabled: this.collectionEnabled,
        consent: this.consentChoice,
        userId: this.userId,
        userProperties: this.userProperties,
        defaultParams: this.defaultParams,
        session: this.session.saved,
        events: [...(this.inFlight?.events ?? []), ...this.queue],
      };
      this.write(this.stateKey, JSON.stringify(saved));
    });
  }

  private write(key: string, value: string): void {
    this.writes = this.writes
      .then(() => this.storage.set(key, value))
      .catch(() => log("warn", "analytics", "the analytics state could not be saved"));
  }

  private followLifecycle(): void {
    effect(() => {
      const background = lifecycle() === "background";
      if (this.stopped) return;
      if (!background) {
        this.session.foreground(this.now());
        return;
      }
      this.session.background(this.now());
      this.flush().catch(() => {});
    });
  }

  private stop(): void {
    this.stopped = true;
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    if (this.storage === deviceStorage) deviceQueues.delete(this.stateKey);
  }

  private async send(nowMs: number, force: boolean): Promise<void> {
    if (this.sending) return;
    this.sending = true;
    try {
      for (let batch = this.takeBatch(nowMs, force); batch; batch = force ? this.takeBatch(nowMs, true) : null) {
        try {
          await this.config.transport.send(batch);
        } catch (error) {
          this.recordFailure(nowMs);
          throw toFirebaseError(error);
        }
        if (this.inFlight === batch) this.inFlight = null;
        this.attempt = 0;
        this.nextSendAtMs = nowMs + this.config.flushIntervalMs;
      }
    } finally {
      this.sending = false;
      this.save();
      try {
        this.onSend?.();
      } finally {
        this.armTimer();
      }
    }
  }

  private takeBatch(nowMs: number, force: boolean): Batch | null {
    if (this.blocked) return null;
    if (this.inFlight) return nowMs >= this.nextSendAtMs ? this.inFlight : null;
    const full = this.queue.length >= this.config.maxBatchSize;
    if (this.queue.length === 0 || !(force || full || nowMs >= this.nextSendAtMs)) return null;
    const { adUserData, adPersonalization } = this.consentChoice;
    this.inFlight = {
      clientId: this.id,
      userId: this.userId,
      userProperties: { ...this.userProperties },
      nonPersonalizedAds: adPersonalization === "denied",
      ...(adUserData ? { adUserData } : {}),
      ...(adPersonalization ? { adPersonalization } : {}),
      events: this.queue.splice(0, this.config.maxBatchSize),
    };
    return this.inFlight;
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
    const backoff = Math.min(this.config.retryBaseMs * 2 ** (this.attempt - 1), this.config.retryMaxMs);
    this.nextSendAtMs = nowMs + backoff;
  }

  private armTimer(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    if (!this.loaded || this.blocked || (this.queue.length === 0 && !this.inFlight)) return;
    const full = !this.inFlight && this.queue.length >= this.config.maxBatchSize;
    const delay = full ? 0 : Math.max(0, this.nextSendAtMs - this.now());
    this.timer = setTimeout(() => {
      this.timer = null;
      this.poll().catch(() => {});
    }, delay);
  }
}
