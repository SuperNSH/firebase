import { Storage } from "nsh";

export interface KeyValueStore {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
}

export class MemoryStore implements KeyValueStore {
  private readonly entries = new Map<string, string>();

  async get(key: string): Promise<string | null> {
    return this.entries.get(key) ?? null;
  }

  async set(key: string, value: string): Promise<void> {
    this.entries.set(key, value);
  }
}

export class StorageStore implements KeyValueStore {
  async get(key: string): Promise<string | null> {
    try {
      return await Storage.getItem(key);
    } catch {
      return null;
    }
  }

  async set(key: string, value: string): Promise<void> {
    try {
      await Storage.setItem(key, value);
    } catch {
    }
  }
}

export function storeKey(projectId: string, appId: string): string {
  return `nsh.firebase.app-check.${appId}${projectId.slice(0, 0)}`;
}

export interface CachedRecord {
  token: string;
  expiresAtMs: number;
}

export function encodeRecord(record: CachedRecord): string {
  return JSON.stringify({ v: 1, token: record.token, expiresAtMs: record.expiresAtMs });
}

export function decodeRecord(text: string): CachedRecord | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return null;
  }
  if (parsed === null || typeof parsed !== "object") {
    return null;
  }
  const record = parsed as Record<string, unknown>;
  const token = typeof record.token === "string" ? record.token : null;
  const expiresAtMs =
    typeof record.expiresAtMs === "number" && Number.isInteger(record.expiresAtMs) && record.expiresAtMs >= 0
      ? record.expiresAtMs
      : null;
  if (record.v !== 1 || token === null || expiresAtMs === null) {
    return null;
  }
  return { token, expiresAtMs };
}
