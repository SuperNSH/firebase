import { CODES, FirebaseError } from "../core";
import type { CustomSignals, RemoteConfigDefaults, RemoteConfigSettings } from "./types";

const MAX_SIGNALS = 100;
const MAX_SIGNAL_KEY_LENGTH = 250;
const MAX_SIGNAL_VALUE_LENGTH = 500;

export const DEFAULT_SETTINGS: RemoteConfigSettings = {
  minimumFetchIntervalMillis: 43_200_000,
  fetchTimeoutMillis: 60_000,
};

function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

export function validateDefaults(defaults: RemoteConfigDefaults): void {
  if (typeof defaults !== "object" || defaults === null || Array.isArray(defaults)) {
    throw invalid("defaults is not an object");
  }
  for (const [key, value] of Object.entries(defaults)) {
    if (typeof value !== "string" && typeof value !== "number" && typeof value !== "boolean") {
      throw invalid(`defaults.${key} is not a string, number or boolean`);
    }
  }
}

export function validateKey(key: string): void {
  if (key === "") throw invalid("the key is empty");
}

export function validateExpiration(seconds: number | undefined): void {
  if (seconds !== undefined && !(Number.isFinite(seconds) && seconds >= 0)) {
    throw invalid("expirationSeconds is not a positive number");
  }
}

export function mergeSettings(
  current: RemoteConfigSettings,
  changes: Partial<RemoteConfigSettings>,
): RemoteConfigSettings {
  if (typeof changes !== "object" || changes === null) throw invalid("settings is not an object");
  const pick = (name: keyof RemoteConfigSettings): number => {
    const value = changes[name] ?? current[name];
    if (!(Number.isFinite(value) && value >= 0)) throw invalid(`settings.${name} is not a positive number`);
    return value;
  };
  return {
    minimumFetchIntervalMillis: pick("minimumFetchIntervalMillis"),
    fetchTimeoutMillis: pick("fetchTimeoutMillis") || DEFAULT_SETTINGS.fetchTimeoutMillis,
  };
}

export function validateSignals(signals: CustomSignals): void {
  if (typeof signals !== "object" || signals === null || Array.isArray(signals)) {
    throw invalid("custom signals is not an object");
  }
  for (const [key, value] of Object.entries(signals)) {
    if (value !== null && typeof value !== "string" && !Number.isFinite(value)) {
      throw invalid(`the custom signal ${key} is not a string, number or null`);
    }
    if (key.length > MAX_SIGNAL_KEY_LENGTH) {
      throw invalid(`a custom signal key is longer than ${MAX_SIGNAL_KEY_LENGTH} characters`);
    }
    if (typeof value === "string" && value.length > MAX_SIGNAL_VALUE_LENGTH) {
      throw invalid(`the custom signal ${key} is longer than ${MAX_SIGNAL_VALUE_LENGTH} characters`);
    }
  }
}

export function mergeSignals(stored: Record<string, string>, changes: CustomSignals): Record<string, string> {
  const merged = { ...stored };
  for (const [key, value] of Object.entries(changes)) {
    if (value === null) delete merged[key];
    else merged[key] = String(value);
  }
  if (Object.keys(merged).length > MAX_SIGNALS) throw invalid(`there are more than ${MAX_SIGNALS} custom signals`);
  return merged;
}
