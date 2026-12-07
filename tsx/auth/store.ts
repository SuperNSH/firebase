import { Storage } from "nsh";

import type { AuthUser } from "./user";

export interface KeyValueStore {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
}

export class MemoryStore implements KeyValueStore {
  private readonly entries = new Map<string, string>();

  seed(entries: Record<string, string>): void {
    for (const [key, value] of Object.entries(entries)) this.entries.set(key, value);
  }

  async get(key: string): Promise<string | null> {
    return this.entries.get(key) ?? null;
  }

  async set(key: string, value: string): Promise<void> {
    this.entries.set(key, value);
  }

  async remove(key: string): Promise<void> {
    this.entries.delete(key);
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

  async remove(key: string): Promise<void> {
    try {
      await Storage.removeItem(key);
    } catch {
    }
  }
}

export function storeKey(appName: string): string {
  return `nsh.firebase.auth.${appName}`;
}

export function encodeSession(user: AuthUser): string {
  return JSON.stringify({
    v: 1,
    uid: user.uid,
    email: user.email,
    isAnonymous: user.isAnonymous,
    idToken: user.idToken,
    refreshToken: user.refreshToken,
    expiresAtMs: user.expiresAtMs,
    nextRefreshAtMs: user.nextRefreshAtMs,
  });
}

export function decodeSession(text: string): AuthUser | null {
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
  const string = (name: string): string | null => {
    const value = record[name];
    return typeof value === "string" ? value : null;
  };
  const uid = string("uid");
  const idToken = string("idToken");
  const refreshToken = string("refreshToken");
  const timestamp = (name: string): number | null => {
    const value = record[name];
    return typeof value === "number" && Number.isInteger(value) && value >= 0 ? value : null;
  };
  const expiresAtMs = timestamp("expiresAtMs");
  const nextRefreshAtMs = timestamp("nextRefreshAtMs");
  if (
    record.v !== 1 ||
    uid === null ||
    idToken === null ||
    refreshToken === null ||
    expiresAtMs === null ||
    nextRefreshAtMs === null ||
    typeof record.isAnonymous !== "boolean"
  ) {
    return null;
  }
  return {
    uid,
    email: string("email"),
    isAnonymous: record.isAnonymous,
    idToken,
    refreshToken,
    expiresAtMs,
    nextRefreshAtMs,
  };
}
