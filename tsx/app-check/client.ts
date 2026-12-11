import {
  FirebaseError,
  getApp,
  isNativeSupported,
  knownCapabilities,
  log,
  nativeCall,
  nativeCallOr,
  nativeOn,
  requestText,
  withDeadline,
} from "../core";
import type { FirebaseApp, WireCalls } from "../core";
import {
  APP_CHECK_CODES,
  emptyDebugToken,
  invalidResponse,
  needsAttestation,
  notActivated,
  providerFailure,
  replyError,
  unavailable,
} from "./error";
import { type AppCheckProvider, type Source, sourceOf } from "./provider";
import { refreshDelay, retryDelay, throttleDelay } from "./schedule";
import { decodeRecord, encodeRecord, storeKey, StorageStore } from "./store";
import type { CachedRecord, KeyValueStore } from "./store";
import { APP_CHECK_BASE, debugExchange, type Exchange, exchangeBody, exchangeUrl, parseTokenReply, recaptchaExchange } from "./wire";

export const NATIVE_GET_TOKEN = "firebase.appCheck.getToken";

const ACTIVATE = "firebase.appCheck.activate";
const AUTO_REFRESH = "firebase.appCheck.setAutoRefresh";
const TOKEN_CHANGED = "firebase.appCheck.tokenChanged";
const RECAPTCHA = "firebase.auth.recaptcha";
const RECAPTCHA_ACTION = "fire_app_check";
const DEFAULT_APP = "[DEFAULT]";
const PROVIDER_TIMEOUT_MS = 30_000;
const STORE_TIMEOUT_MS = 5_000;

export interface AppCheckOptions {
  provider?: AppCheckProvider;
  isTokenAutoRefreshEnabled?: boolean;
  debugToken?: string;
  baseUrl?: string;
}

export interface AppCheckActivation extends AppCheckOptions {
  provider: AppCheckProvider;
}

export interface GetTokenOptions {
  debug?: boolean;
  forceRefresh?: boolean;
}

export interface AppCheckToken {
  token: string;
  expiresAtMs: number | null;
}

export type AppCheckTokenListener = (token: AppCheckToken) => void;

export interface AppCheckTokenObserver {
  next?: AppCheckTokenListener;
  error?: (error: FirebaseError) => void;
  complete?: () => void;
}

type GetTokenArgs = WireCalls[typeof NATIVE_GET_TOKEN]["args"];
type Route = "native" | "pure";

interface Activation {
  source: Source;
  route: Promise<Route> | null;
}

interface Flight {
  forced: boolean;
  token: Promise<AppCheckToken>;
}

const shared = new WeakMap<FirebaseApp, AppCheck>();

export class AppCheck {
  readonly app: FirebaseApp;
  private readonly store: KeyValueStore;
  private readonly heard = new Map<AppCheckTokenObserver, string | null>();
  private readonly restored: Promise<void>;
  private debugToken: string;
  private baseUrl: string;
  private cached: CachedRecord | null = null;
  private latest: AppCheckToken | null = null;
  private activation: Activation | null = null;
  private autoRefresh: boolean | undefined;
  private flight: Flight | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private failures = 0;
  private throttle: { failures: number; until: number } | null = null;
  private offEvents: (() => void) | null = null;
  private offDelete: (() => void) | null = null;

  constructor(app: FirebaseApp, options: AppCheckOptions = {}, store: KeyValueStore = new StorageStore()) {
    this.app = app;
    this.store = store;
    this.debugToken = options.debugToken ?? "";
    this.baseUrl = options.baseUrl ?? APP_CHECK_BASE;
    this.restored = this.restore();
  }

  async restore(): Promise<void> {
    const text = await this.stored(() => this.store.get(this.storeKey()));
    this.cached = text === null ? null : decodeRecord(text);
    if (!this.validToken()) this.cached = null;
    this.latest ??= this.cached;
  }

  async activate(options: AppCheckActivation): Promise<void> {
    const source = sourceOf(options.provider);
    this.app.assertActive();
    const previous = shared.get(this.app);
    if (previous && previous !== this) previous.deactivate();
    shared.set(this.app, this);
    this.offDelete ??= this.app.onDelete(() => this.dispose());
    this.debugToken = options.debugToken ?? this.debugToken;
    this.baseUrl = options.baseUrl ?? this.baseUrl;
    this.autoRefresh = options.isTokenAutoRefreshEnabled ?? this.autoRefresh ?? this.app.automaticDataCollectionEnabled;
    this.throttle = null;
    this.failures = 0;
    this.flight = null;
    const activation: Activation = { source, route: null };
    this.activation = activation;
    this.app.setAppCheckTokenProvider(async (request) => {
      const { token } = request.limitedUse ? await this.getLimitedUseToken() : await this.getToken(request.forceRefresh);
      return token;
    });
    const route = await this.routeOf(activation);
    await this.restored;
    if (route === "pure") this.schedule();
  }

  async getToken(call: boolean | GetTokenOptions = {}): Promise<AppCheckToken> {
    const { debug = false, forceRefresh = false } = typeof call === "boolean" ? { forceRefresh: call } : call;
    this.app.assertActive();
    const { activation } = this;
    if (!activation || debug) return this.withoutActivation(debug, forceRefresh);
    const route = await this.routeOf(activation);
    if (route === "pure") return this.pureToken(activation.source, forceRefresh);
    return this.share(forceRefresh, () => this.nativeToken({ ...this.appArg(), ...(forceRefresh ? { forceRefresh } : {}) }));
  }

  async getLimitedUseToken(): Promise<AppCheckToken> {
    this.app.assertActive();
    const { activation } = this;
    if (!activation) throw notActivated();
    if ((await this.routeOf(activation)) === "native") return this.nativeToken({ ...this.appArg(), limitedUse: true });
    return this.mint(activation.source, true);
  }

  async setTokenAutoRefreshEnabled(enabled: boolean): Promise<void> {
    this.app.assertActive();
    this.autoRefresh = enabled;
    const route = this.activation ? await this.routeOf(this.activation) : "native";
    if (route === "pure") this.schedule();
    else await nativeCallOr(AUTO_REFRESH, { ...this.appArg(), enabled }, async () => {});
  }

  onTokenChanged(
    nextOrObserver: AppCheckTokenListener | AppCheckTokenObserver,
    error?: (error: FirebaseError) => void,
    _complete?: () => void,
  ): () => void {
    const observer: AppCheckTokenObserver =
      typeof nextOrObserver === "function" ? { next: nextOrObserver, error } : { ...nextOrObserver };
    this.heard.set(observer, null);
    void this.restored.then(() => this.replay(observer));
    this.offDelete ??= this.app.onDelete(() => this.dispose());
    this.offEvents ??= nativeOn(TOKEN_CHANGED, ({ app, token, expiresAtMs }) => {
      if (app === this.app.name) this.announce({ token, expiresAtMs });
    });
    return () => {
      this.heard.delete(observer);
      if (this.heard.size > 0) return;
      this.offEvents?.();
      this.offEvents = null;
    };
  }

  private async withoutActivation(debug: boolean, forceRefresh: boolean): Promise<AppCheckToken> {
    const reply = await nativeCallOr(NATIVE_GET_TOKEN, { debug }, async () => null);
    if (reply) return readToken(reply);
    if (!debug) throw needsAttestation();
    if (this.debugToken.trim() === "") throw emptyDebugToken();
    return this.pureToken({ kind: "debug", debugToken: this.debugToken }, forceRefresh);
  }

  private routeOf(activation: Activation): Promise<Route> {
    if (activation.route) return activation.route;
    const route = this.chooseRoute(activation.source);
    activation.route = route;
    route.catch(() => {
      if (activation.route === route) activation.route = null;
    });
    return route;
  }

  private async chooseRoute(source: Source): Promise<Route> {
    switch (source.kind) {
      case "custom":
        return "pure";
      case "debug": {
        const debugToken = source.debugToken || this.debugToken;
        return this.activateNative("debug", debugToken ? { debugToken } : {}, true);
      }
      case "recaptcha": {
        const inPage = await isNativeSupported(RECAPTCHA);
        if (inPage && knownCapabilities()?.features.includes("recaptcha")) return "pure";
        const { siteKey, enterprise } = source;
        return this.activateNative(enterprise ? "recaptchaEnterprise" : "recaptcha", { siteKey }, false);
      }
      case "native":
        return this.activateNative(source.provider, {}, false);
      case "none":
        throw unavailable("App Check without a provider for this platform");
    }
  }

  private async activateNative(
    provider: WireCalls[typeof ACTIVATE]["args"]["provider"],
    extra: { debugToken?: string; siteKey?: string },
    hasPure: boolean,
  ): Promise<Route> {
    let route: Route = "native";
    const autoRefresh = this.autoRefresh === true;
    await nativeCallOr(ACTIVATE, { ...this.appArg(), provider, ...extra, autoRefresh }, async () => {
      if (!hasPure) throw unavailable(`the App Check provider ${provider}`);
      route = "pure";
    });
    return route;
  }

  private async nativeToken(args: GetTokenArgs): Promise<AppCheckToken> {
    const token = readToken(await nativeCall(NATIVE_GET_TOKEN, args));
    if (!args.limitedUse) this.announce(token);
    return token;
  }

  private async pureToken(source: Source, forceRefresh: boolean): Promise<AppCheckToken> {
    await this.restored;
    const valid = this.validToken();
    if (!forceRefresh && valid) return { token: valid.token, expiresAtMs: valid.expiresAtMs };
    const { activation } = this;
    return this.share(forceRefresh, async () => {
      const record = await this.mint(source, false);
      if (this.activation === activation && !this.app.deleted) await this.keep(record);
      return record;
    });
  }

  private validToken(): CachedRecord | null {
    return this.cached !== null && Date.now() < this.cached.expiresAtMs ? this.cached : null;
  }

  private share(forced: boolean, work: () => Promise<AppCheckToken>): Promise<AppCheckToken> {
    if (this.flight && (this.flight.forced || !forced)) return this.flight.token;
    const flight: Flight = { forced, token: work() };
    this.flight = flight;
    const land = () => {
      if (this.flight === flight) this.flight = null;
    };
    flight.token.then(land, (error: FirebaseError) => {
      land();
      this.notify((observer) => observer.error?.(error));
    });
    return flight.token;
  }

  private async mint(source: Source, limitedUse: boolean): Promise<CachedRecord> {
    switch (source.kind) {
      case "custom":
        return customToken(source.getToken, limitedUse);
      case "debug": {
        const debugToken = source.debugToken || this.debugToken;
        if (debugToken.trim() === "") throw emptyDebugToken();
        return this.exchange(debugExchange(debugToken), limitedUse);
      }
      case "recaptcha":
        return this.exchangeRecaptcha(source.siteKey, source.enterprise, limitedUse);
      case "native":
      case "none":
        throw unavailable("App Check attestation");
    }
  }

  private async exchangeRecaptcha(siteKey: string, enterprise: boolean, limitedUse: boolean): Promise<CachedRecord> {
    const wait = (this.throttle?.until ?? 0) - Date.now();
    if (wait > 0) {
      throw new FirebaseError(APP_CHECK_CODES.throttled, `the exchange failed before; it can run again in ${wait} ms`);
    }
    let token: string;
    try {
      const reply = await nativeCallOr(RECAPTCHA, { siteKey, action: RECAPTCHA_ACTION, enterprise }, async () => {
        throw unavailable("reCAPTCHA");
      });
      token = reply.token;
    } catch (error) {
      throw providerFailure(error, "reCAPTCHA");
    }
    const record = await this.exchange(recaptchaExchange(token, enterprise), limitedUse, (status) => {
      const failures = (this.throttle?.failures ?? 0) + 1;
      this.throttle = { failures, until: Date.now() + throttleDelay(status, failures) };
    });
    this.throttle = null;
    return record;
  }

  private async exchange(
    exchange: Exchange,
    limitedUse: boolean,
    refused: (status: number) => void = () => {},
  ): Promise<CachedRecord> {
    const now = Date.now();
    const { projectId, appId, apiKey } = this.app.options;
    const response = await requestText(exchangeUrl(this.baseUrl, exchange.method, projectId, appId, apiKey), {
      method: "POST",
      headers: { "Content-Type": "application/json", ...restrictedKeyHeaders() },
      body: exchangeBody(exchange, limitedUse),
      timeoutMs: PROVIDER_TIMEOUT_MS,
    });
    if (!response.ok) {
      refused(response.status);
      throw replyError(response.status, response.text, exchange.method === "exchangeDebugToken");
    }
    const reply = parseTokenReply(response.text);
    return { token: reply.token, expiresAtMs: now + reply.ttlMs };
  }

  private async keep(record: CachedRecord): Promise<void> {
    this.cached = record;
    this.failures = 0;
    this.schedule();
    this.announce(record);
    await this.stored(() => this.store.set(this.storeKey(), encodeRecord(record)));
  }

  private schedule(): void {
    clearTimeout(this.timer);
    const { activation, cached } = this;
    if (!this.autoRefresh || !activation) return;
    const next = cached ? refreshDelay(cached.expiresAtMs - Date.now()) : 0;
    const delay = this.failures > 0 ? retryDelay(this.failures) : next;
    this.timer = setTimeout(() => {
      this.pureToken(activation.source, this.validToken() !== null).catch(() => {
        if (this.activation !== activation) return;
        this.failures += 1;
        this.schedule();
      });
    }, delay);
  }

  private announce(token: AppCheckToken): void {
    this.latest = token;
    this.notify((observer) => this.tell(observer, token));
  }

  private replay(observer: AppCheckTokenObserver): void {
    const { latest } = this;
    if (!latest) return;
    if (latest.expiresAtMs !== null && latest.expiresAtMs <= Date.now()) return;
    this.notify((known) => this.tell(known, latest), [observer]);
  }

  private tell(observer: AppCheckTokenObserver, { token, expiresAtMs }: AppCheckToken): void {
    if (!this.heard.has(observer) || this.heard.get(observer) === token) return;
    this.heard.set(observer, token);
    observer.next?.({ token, expiresAtMs });
  }

  private notify(call: (observer: AppCheckTokenObserver) => void, observers = [...this.heard.keys()]): void {
    for (const observer of observers) {
      try {
        call(observer);
      } catch {
        log("error", "app-check", "an App Check token listener threw");
      }
    }
  }

  private async stored<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await withDeadline("the App Check store", STORE_TIMEOUT_MS, undefined, async () => work());
    } catch {
      log("warn", "app-check", "the App Check store failed; tokens are kept in memory");
      return null;
    }
  }

  private storeKey(): string {
    return storeKey(this.app.options.projectId, this.app.options.appId);
  }

  private appArg(): { app?: string } {
    return this.app.name === DEFAULT_APP ? {} : { app: this.app.name };
  }

  private deactivate(): void {
    clearTimeout(this.timer);
    this.activation = null;
  }

  private dispose(): void {
    this.deactivate();
    this.heard.clear();
    this.offEvents?.();
    this.offEvents = null;
  }
}

function readToken(reply: unknown): AppCheckToken {
  const { token, expiresAtMs } = (reply ?? {}) as { token?: unknown; expiresAtMs?: unknown };
  if (typeof token !== "string" || token === "") {
    throw invalidResponse(`\`${NATIVE_GET_TOKEN}\` answered without a token`);
  }
  return { token, expiresAtMs: typeof expiresAtMs === "number" ? expiresAtMs : null };
}

async function customToken(
  getToken: (request: { limitedUse: boolean }) => Promise<unknown>,
  limitedUse: boolean,
): Promise<CachedRecord> {
  let reply: { token?: unknown; expireTimeMillis?: unknown } | null;
  try {
    reply = await withDeadline("the custom App Check provider", PROVIDER_TIMEOUT_MS, undefined, async () =>
      getToken({ limitedUse }) as Promise<typeof reply>,
    );
  } catch (error) {
    throw providerFailure(error, "the custom App Check provider");
  }
  const { token, expireTimeMillis } = reply ?? {};
  if (typeof token !== "string" || token === "" || !Number.isFinite(expireTimeMillis)) {
    throw invalidResponse("the custom App Check provider answered without a token and its expireTimeMillis");
  }
  return { token, expiresAtMs: Math.trunc(expireTimeMillis as number) };
}

function restrictedKeyHeaders(): Record<string, string> {
  const { platform, applicationId, signingSha1 } = knownCapabilities() ?? {};
  if (!applicationId || platform === "web") return {};
  if (platform !== "android") return { "X-Ios-Bundle-Identifier": applicationId };
  return { "X-Android-Package": applicationId, ...(signingSha1 ? { "X-Android-Cert": signingSha1 } : {}) };
}

export function getAppCheck(app: FirebaseApp = getApp(), options?: AppCheckOptions): AppCheck {
  if (options) return new AppCheck(app, options);
  let client = shared.get(app);
  if (!client) {
    client = new AppCheck(app);
    shared.set(app, client);
  }
  return client;
}

export function initializeAppCheck(app: FirebaseApp = getApp(), options?: AppCheckOptions): AppCheck {
  sourceOf(options?.provider);
  app.assertActive();
  const client = getAppCheck(app);
  client.activate(options as AppCheckActivation).catch((error: FirebaseError) => {
    log("warn", "app-check", `App Check is not active: ${error.code}`);
  });
  return client;
}

export function getToken(appCheck: AppCheck, forceRefresh = false): Promise<AppCheckToken> {
  return appCheck.getToken(forceRefresh);
}

export function getLimitedUseToken(appCheck: AppCheck): Promise<AppCheckToken> {
  return appCheck.getLimitedUseToken();
}

export function setTokenAutoRefreshEnabled(appCheck: AppCheck, isAutoRefreshEnabled: boolean): void {
  appCheck.setTokenAutoRefreshEnabled(isAutoRefreshEnabled).catch((error: FirebaseError) => {
    log("warn", "app-check", `App Check auto refresh was not changed: ${error.code}`);
  });
}

export function onTokenChanged(
  appCheck: AppCheck,
  nextOrObserver: AppCheckTokenListener | AppCheckTokenObserver,
  error?: (error: FirebaseError) => void,
  complete?: () => void,
): () => void {
  return appCheck.onTokenChanged(nextOrObserver, error, complete);
}
