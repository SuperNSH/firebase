import type { FetchResponse, RemoteConfigStatus } from "./types";

const RECORD_VERSION = 1;
const MAX_BACKOFF_MS = 4 * 60 * 60 * 1000;

export interface Backoff {
  endMs: number;
  failures: number;
}

export interface ConfigState {
  status: RemoteConfigStatus;
  fetchTimeMs: number | null;
  fetched: FetchResponse | null;
  active: Record<string, string> | null;
  activeEtag: string | null;
  activeVersion: number;
  signals: Record<string, string>;
  throttle: Backoff | null;
  realtime: Backoff | null;
}

export function emptyState(): ConfigState {
  return {
    status: "no_fetch_yet",
    fetchTimeMs: null,
    fetched: null,
    active: null,
    activeEtag: null,
    activeVersion: 0,
    signals: {},
    throttle: null,
    realtime: null,
  };
}

export function stateKey(appName: string, namespace: string): string {
  return `nsh.firebase.remote-config.${appName}.${namespace}`;
}

export function encodeState(appId: string, state: ConfigState): string {
  return JSON.stringify({ v: RECORD_VERSION, appId, ...state });
}

const isObject = (value: unknown) => typeof value === "object" && value !== null && !Array.isArray(value);
const isObjectOrNull = (value: unknown) => value === null || isObject(value);

export function decodeState(appId: string, text: string): ConfigState | null {
  let record: (ConfigState & { v?: unknown; appId?: unknown }) | null;
  try {
    record = JSON.parse(text);
  } catch {
    return null;
  }
  if (!record || record.v !== RECORD_VERSION || record.appId !== appId || !isObject(record.signals)) return null;
  const { status, fetchTimeMs, fetched, active, activeEtag, activeVersion, signals, throttle, realtime } = record;
  if (![fetched, active, throttle, realtime].every(isObjectOrNull)) return null;
  return { status, fetchTimeMs, fetched, active, activeEtag, activeVersion, signals, throttle, realtime };
}

export function backoff(failures: number, intervalMs: number, now: number): Backoff {
  const base = intervalMs * 2 ** failures;
  const jitter = base * 0.5 * (Math.random() - 0.5) * 2;
  return { endMs: now + Math.min(MAX_BACKOFF_MS, Math.round(base + jitter)), failures: failures + 1 };
}

function fingerprints(config: Record<string, string>, response: FetchResponse | null): Map<string, string> {
  const experiments = (response?.experiments ?? []).filter((item) => !item.experimentId.startsWith("_exp_rollout"));
  const rollouts = response?.rollouts ?? [];
  return new Map(
    Object.entries(config).map(([key, value]) => [
      key,
      JSON.stringify([
        value,
        experiments
          .filter((item) => item.affectedParameterKeys?.includes(key))
          .map((item) => [item.experimentId, item.variantId, item.timeToLiveMillis, item.triggerTimeoutMillis]),
        rollouts
          .filter((item) => item.affectedParameterKeys?.includes(key))
          .map((item) => [item.rolloutId, item.variantId]),
      ]),
    ]),
  );
}

export function changedKeys(
  active: Record<string, string>,
  before: FetchResponse | null,
  after: FetchResponse,
): Set<string> {
  const old = fingerprints(active, before);
  const now = fingerprints(after.config ?? {}, after);
  return new Set([...now.keys(), ...old.keys()].filter((key) => now.get(key) !== old.get(key)));
}
