import { Storage } from "nsh";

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
  return `nsh.firebase.installations.${appName}`;
}

export interface StoredInstallation {
  fid: string;
  refreshToken: string;
}

export function encodeInstallation(stored: StoredInstallation): string {
  return JSON.stringify({ v: 1, fid: stored.fid, refreshToken: stored.refreshToken });
}

export function decodeInstallation(text: string): StoredInstallation | null {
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
  const fid = string("fid");
  const refreshToken = string("refreshToken");
  if (record.v !== 1 || fid === null || refreshToken === null) {
    return null;
  }
  return { fid, refreshToken };
}
