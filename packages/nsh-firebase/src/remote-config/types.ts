export type RemoteConfigDefaults = Record<string, string | number | boolean>;

export type RemoteConfigStatus = "no_fetch_yet" | "success" | "failure";

export interface FetchAndActivateResult {
  activated: boolean;
  lastFetchStatus: string;
}

export interface RemoteConfigTransport {
  fetchTemplate(): Promise<unknown>;
}

export interface RemoteConfigConfig {
  transport?: RemoteConfigTransport;
  forcePure?: boolean;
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
  readonly lastFetchStatus: RemoteConfigStatus;
  setDefaults(defaults: RemoteConfigDefaults): Promise<void>;
  getDefaults(): Promise<RemoteConfigDefaults>;
  fetchAndActivate(): Promise<FetchAndActivateResult>;
  get(key: string): Promise<string | null>;
  getString(key: string): Promise<string>;
  getBoolean(key: string): Promise<boolean>;
  getNumber(key: string): Promise<number>;
}
