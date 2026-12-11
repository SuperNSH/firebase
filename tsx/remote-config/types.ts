import type { FirebaseApp, FirebaseError } from "../core";
import type { KeyValueStore } from "../installations";
import type { RemoteConfigValue } from "./value";

export type RemoteConfigDefaults = Record<string, string | number | boolean>;

export type RemoteConfigStatus = "no_fetch_yet" | "success" | "failure" | "throttled";
export type FetchStatus = RemoteConfigStatus;

export type ValueSource = "static" | "default" | "remote";

export type RemoteConfigLogLevel = "debug" | "error" | "silent";

export interface FirebaseRemoteConfigObject {
  [key: string]: string;
}

export interface FirebaseExperimentDescription {
  experimentId: string;
  variantId: string;
  experimentStartTime?: string;
  triggerTimeoutMillis?: string;
  timeToLiveMillis?: string;
  affectedParameterKeys?: string[];
}

export interface FirebaseRolloutMetadata {
  rolloutId: string;
  variantId: string;
  affectedParameterKeys?: string[];
}

export interface FetchResponse {
  status: number;
  eTag?: string;
  config?: FirebaseRemoteConfigObject;
  templateVersion?: number;
  experiments?: FirebaseExperimentDescription[];
  rollouts?: FirebaseRolloutMetadata[];
}

export interface RemoteConfigOptions {
  templateId?: string;
  initialFetchResponse?: FetchResponse;
}

export interface RemoteConfigSettings {
  minimumFetchIntervalMillis: number;
  fetchTimeoutMillis: number;
}

export interface RemoteConfigInfo {
  lastFetchStatus: RemoteConfigStatus;
  fetchTimeMillis: number;
}

export interface CustomSignals {
  [key: string]: string | number | null;
}

export interface ConfigUpdate {
  getUpdatedKeys(): Set<string>;
}

export interface ConfigUpdateObserver {
  next: (configUpdate: ConfigUpdate) => void;
  error: (error: FirebaseError) => void;
  complete: () => void;
}

export type Unsubscribe = () => void;

export interface FetchAndActivateResult {
  activated: boolean;
  lastFetchStatus: string;
}

export interface RemoteConfigTransport {
  fetchTemplate(): Promise<unknown>;
}

export interface RemoteConfigConfig extends RemoteConfigOptions {
  transport?: RemoteConfigTransport;
  forcePure?: boolean;
}

export interface RemoteConfigParts extends RemoteConfigOptions {
  app?: FirebaseApp;
  store?: KeyValueStore;
}

export interface ParsedCondition {
  name: string;
  expression: string;
  tagColor: string | null;
}

export interface ParsedParameter {
  defaultValue: string | null;
  conditionalValues: Record<string, string>;
  description: string | null;
  valueType: string | null;
}

export interface ParsedRemoteConfigTemplate {
  conditions: ParsedCondition[];
  parameters: Record<string, ParsedParameter>;
  version: Record<string, unknown> | null;
  resolvedValues: Record<string, string>;
}

export interface RemoteConfigClient {
  readonly app: FirebaseApp | null;
  readonly lastFetchStatus: RemoteConfigStatus;
  readonly fetchTimeMillis: number;
  settings: RemoteConfigSettings;
  defaultConfig: RemoteConfigDefaults;
  ensureInitialized(): Promise<void>;
  setConfigSettings(settings: Partial<RemoteConfigSettings>): Promise<void>;
  setDefaultsFromResource(resourceName: string): Promise<void>;
  fetch(expirationSeconds?: number): Promise<void>;
  activate(): Promise<boolean>;
  reset(): Promise<void>;
  setCustomSignals(signals: CustomSignals): Promise<void>;
  onConfigUpdate(observer: ConfigUpdateObserver): Unsubscribe;
  setLogLevel(level: RemoteConfigLogLevel): void;
  info(): Promise<RemoteConfigInfo>;
  getAll(): Promise<Record<string, RemoteConfigValue>>;
  getValue(key: string): Promise<RemoteConfigValue>;
  current(key: string): RemoteConfigValue;
  currentAll(): Record<string, RemoteConfigValue>;
  setDefaults(defaults: RemoteConfigDefaults): Promise<void>;
  getDefaults(): Promise<RemoteConfigDefaults>;
  fetchAndActivate(): Promise<FetchAndActivateResult>;
  get(key: string): Promise<string | null>;
  getString(key: string): Promise<string>;
  getBoolean(key: string): Promise<boolean>;
  getNumber(key: string): Promise<number>;
}
