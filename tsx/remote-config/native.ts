import { CODES, FirebaseError, log, toFirebaseError } from "../core";
import type { FirebaseApp, FirebaseTier, WireCalls } from "../core";
import type {
  ConfigUpdateObserver,
  CustomSignals,
  FetchAndActivateResult,
  RemoteConfigClient,
  RemoteConfigDefaults,
  RemoteConfigInfo,
  RemoteConfigLogLevel,
  RemoteConfigSettings,
  RemoteConfigStatus,
  Unsubscribe,
} from "./types";
import { own, RemoteConfigValue, STATIC_VALUE } from "./value";
import {
  DEFAULT_SETTINGS,
  mergeSettings,
  validateDefaults,
  validateExpiration,
  validateKey,
  validateSignals,
} from "./validate";
import { RC_CODES } from "./codes";

export const NATIVE_SET_DEFAULTS = "firebase.remote-config.setDefaults";
export const NATIVE_GET_DEFAULTS = "firebase.remote-config.getDefaults";
export const NATIVE_FETCH_AND_ACTIVATE = "firebase.remote-config.fetchAndActivate";
export const NATIVE_GET = "firebase.remote-config.get";

const UPDATED = "firebase.remote-config.updated";
const UPDATE_ERROR = "firebase.remote-config.updateError";
const DEFAULT_APP = "[DEFAULT]";

export type NativeName = Extract<keyof WireCalls, `firebase.remote-config.${string}`>;
export type NativeCaller = Pick<FirebaseTier, "on"> & {
  call(name: NativeName, args: Record<string, unknown>): Promise<unknown>;
};

function hostError(handler: string, problem: string): FirebaseError {
  return new FirebaseError(CODES.hostError, `the ${handler} handler returned ${problem}`);
}

function objectOf(result: unknown, handler: string): Record<string, unknown> {
  if (typeof result !== "object" || result === null) {
    throw hostError(handler, "a non-object answer");
  }
  return result as Record<string, unknown>;
}

function defaultsOf(result: unknown): RemoteConfigDefaults {
  const reply = objectOf(result, NATIVE_GET_DEFAULTS);
  const map = typeof reply.map === "object" && reply.map !== null ? reply.map : reply;
  if (Object.values(map).some((value) => typeof value === "object" && value !== null)) {
    throw hostError(NATIVE_GET_DEFAULTS, "a default that is not a string, number or boolean");
  }
  return map as RemoteConfigDefaults;
}

export function statusOf(status: unknown): RemoteConfigStatus {
  switch (status) {
    case "success":
    case "failure":
    case "throttled":
      return status;
    case "throttle":
      return "throttled";
    default:
      return "no_fetch_yet";
  }
}

function valueOf(reply: Record<string, unknown>, handler: string): RemoteConfigValue {
  const { value, source } = reply;
  if (value === null || value === undefined) return STATIC_VALUE;
  if (typeof value !== "string") throw hostError(handler, "a non-string `value`");
  return new RemoteConfigValue(value, source === "static" || source === "default" ? source : "remote");
}

export class NativeRemoteConfig implements RemoteConfigClient {
  readonly app: FirebaseApp | null;
  private readonly caller: NativeCaller;
  private readonly appName: string;
  private readonly observers = new Set<{ observer: ConfigUpdateObserver }>();
  private status: RemoteConfigStatus = "no_fetch_yet";
  private fetchedAtMs = -1;
  private config: RemoteConfigSettings = { ...DEFAULT_SETTINGS };
  private defaults: RemoteConfigDefaults = {};
  private values: Record<string, RemoteConfigValue> = {};
  private stopHearing: (() => void) | null = null;
  private following: Promise<void> = Promise.resolve();

  constructor(tier: FirebaseTier | NativeCaller, app: FirebaseApp | null = null) {
    this.caller = tier;
    this.app = app;
    this.appName = app?.name ?? DEFAULT_APP;
  }

  get lastFetchStatus(): RemoteConfigStatus {
    return this.status;
  }

  get fetchTimeMillis(): number {
    return this.fetchedAtMs;
  }

  get settings(): RemoteConfigSettings {
    return { ...this.config };
  }

  set settings(settings: RemoteConfigSettings) {
    this.setConfigSettings(settings).catch((error) => this.report("settings", error));
  }

  get defaultConfig(): RemoteConfigDefaults {
    return { ...this.defaults };
  }

  set defaultConfig(defaults: RemoteConfigDefaults) {
    validateDefaults(defaults);
    this.defaults = { ...defaults };
    this.setDefaults(defaults).catch((error) => this.report("defaultConfig", error));
  }

  async setConfigSettings(settings: Partial<RemoteConfigSettings>): Promise<void> {
    this.config = mergeSettings(this.config, settings);
    await this.call("firebase.remote-config.configure", {
      minimumFetchIntervalMs: this.config.minimumFetchIntervalMillis,
      fetchTimeoutMs: this.config.fetchTimeoutMillis,
    });
  }

  async setDefaults(defaults: RemoteConfigDefaults): Promise<void> {
    validateDefaults(defaults);
    await this.call(NATIVE_SET_DEFAULTS, { map: defaults });
    this.defaults = { ...defaults };
    await this.remember();
  }

  async getDefaults(): Promise<RemoteConfigDefaults> {
    return defaultsOf(await this.call(NATIVE_GET_DEFAULTS));
  }

  async setDefaultsFromResource(resourceName: string): Promise<void> {
    if (resourceName === "") throw new FirebaseError(CODES.invalidArgument, "the resource name is empty");
    await this.call("firebase.remote-config.setDefaultsFromResource", { name: resourceName });
    await this.remember();
  }

  async ensureInitialized(): Promise<void> {
    await this.call("firebase.remote-config.ensureInitialized");
    await this.remember();
    await this.info().catch((error) => this.report("info", error));
  }

  async info(): Promise<RemoteConfigInfo> {
    this.noteFetch(await this.call("firebase.remote-config.info"));
    return { lastFetchStatus: this.status, fetchTimeMillis: this.fetchedAtMs };
  }

  async fetch(expirationSeconds?: number): Promise<void> {
    validateExpiration(expirationSeconds);
    const args = expirationSeconds === undefined ? {} : { expirationSeconds };
    this.noteFetch(await this.fetching(this.call("firebase.remote-config.fetch", args)));
  }

  async activate(): Promise<boolean> {
    const name = "firebase.remote-config.activate";
    const { activated } = objectOf(await this.call(name), name);
    if (typeof activated !== "boolean") throw hostError(name, "no `activated` boolean");
    await this.remember();
    return activated;
  }

  async fetchAndActivate(): Promise<FetchAndActivateResult> {
    const reply = await this.fetching(this.call(NATIVE_FETCH_AND_ACTIVATE));
    const { activated, lastFetchStatus } = objectOf(reply, NATIVE_FETCH_AND_ACTIVATE);
    if (typeof activated !== "boolean" || typeof lastFetchStatus !== "string") {
      throw hostError(NATIVE_FETCH_AND_ACTIVATE, "no `activated` boolean and `lastFetchStatus` string");
    }
    this.noteFetch(reply);
    await this.remember();
    return { activated, lastFetchStatus: this.status };
  }

  async setCustomSignals(signals: CustomSignals): Promise<void> {
    validateSignals(signals);
    await this.call("firebase.remote-config.setCustomSignals", { signals });
  }

  async reset(): Promise<void> {
    await this.call("firebase.remote-config.reset");
    this.defaults = {};
    this.config = { ...DEFAULT_SETTINGS };
    this.status = "no_fetch_yet";
    this.fetchedAtMs = -1;
    this.values = {};
  }

  async getAll(): Promise<Record<string, RemoteConfigValue>> {
    const name = "firebase.remote-config.getAll";
    const { values } = objectOf(await this.call(name), name);
    this.values = Object.fromEntries(
      Object.entries(objectOf(values, name)).map(([key, value]) => [key, valueOf(objectOf(value, name), name)]),
    );
    return { ...this.values };
  }

  async getValue(key: string): Promise<RemoteConfigValue> {
    validateKey(key);
    const reply = await this.call(NATIVE_GET, { key });
    return valueOf(objectOf(reply, NATIVE_GET), NATIVE_GET);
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

  current(key: string): RemoteConfigValue {
    const value = own(this.values, key);
    if (value?.getSource() === "remote") return value;
    const fallback = own(this.defaults, key);
    if (fallback !== undefined) return new RemoteConfigValue(String(fallback), "default");
    return value ?? STATIC_VALUE;
  }

  currentAll(): Record<string, RemoteConfigValue> {
    const keys = Object.keys({ ...this.defaults, ...this.values });
    return Object.fromEntries(keys.map((key) => [key, this.current(key)]));
  }

  onConfigUpdate(observer: ConfigUpdateObserver): Unsubscribe {
    const entry = { observer };
    this.observers.add(entry);
    this.follow();
    return () => {
      if (this.observers.delete(entry)) this.follow();
    };
  }

  setLogLevel(_level: RemoteConfigLogLevel): void {}

  private async call(name: NativeName, args: Record<string, unknown> = {}): Promise<unknown> {
    try {
      return await this.caller.call(name, this.appName === DEFAULT_APP ? args : { app: this.appName, ...args });
    } catch (error) {
      throw toFirebaseError(error);
    }
  }

  private async fetching(reply: Promise<unknown>): Promise<unknown> {
    try {
      return await reply;
    } catch (error) {
      this.status = (error as FirebaseError).code === RC_CODES.throttled ? "throttled" : "failure";
      throw error;
    }
  }

  private noteFetch(reply: unknown): void {
    const { lastFetchStatus, fetchTimeMs } = objectOf(reply, "firebase.remote-config.info");
    this.status = statusOf(lastFetchStatus);
    if (typeof fetchTimeMs === "number") this.fetchedAtMs = fetchTimeMs;
  }

  private async remember(): Promise<void> {
    await this.getAll().catch((error) => this.report("getAll", error));
  }

  private report(what: string, error: unknown): void {
    log("debug", "remote-config", `${what} failed: ${toFirebaseError(error).code}`);
  }

  private follow(): void {
    this.following = this.following.then(async () => {
      const wanted = this.observers.size > 0;
      if (wanted === (this.stopHearing !== null)) return;
      if (wanted) await this.startUpdates();
      else await this.stopUpdates();
    });
  }

  private async startUpdates(): Promise<void> {
    this.stopHearing = this.hear();
    try {
      await this.call("firebase.remote-config.startUpdates");
    } catch (error) {
      this.stopHearing();
      this.stopHearing = null;
      this.tell((observer) => observer.error(error as FirebaseError));
      this.observers.clear();
    }
  }

  private async stopUpdates(): Promise<void> {
    this.stopHearing?.();
    this.stopHearing = null;
    await this.call("firebase.remote-config.stopUpdates").catch((error) => this.report("stopUpdates", error));
  }

  private hear(): () => void {
    const offUpdated = this.caller.on(UPDATED, (payload) => {
      const { app, keys } = payload as { app?: unknown; keys?: unknown };
      if (app !== this.appName || !Array.isArray(keys)) return;
      this.tell((observer) => observer.next({ getUpdatedKeys: () => new Set(keys) }));
    });
    const offError = this.caller.on(UPDATE_ERROR, (payload) => {
      const { app, code, message } = payload as { app?: unknown; code?: unknown; message?: unknown };
      if (app !== this.appName) return;
      const error = new FirebaseError(
        typeof code === "string" ? code : RC_CODES.streamError,
        typeof message === "string" ? message : "the update stream failed",
      );
      this.tell((observer) => observer.error(error));
    });
    return () => {
      offUpdated();
      offError();
    };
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
