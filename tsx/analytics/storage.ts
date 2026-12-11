import { Storage } from "nsh";
import type { AnalyticsKeyValueStorage, AnalyticsStorage } from "./types";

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

export const deviceStorage: AnalyticsStorage = {
  get: (key) => Storage.getItem(key),
  set: (key, value) => Storage.setItem(key, value),
};

export function randomClientId(): string {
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
