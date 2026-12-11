import { Storage } from "nsh";

import type { MultiFactorInfo } from "./mfa";
import type { AuthUser, UserInfo, UserMetadata } from "./user";
import { listOf, textOf, type Reply } from "./wire";

export interface KeyValueStore {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
  setAccessGroup?(group: string | null): Promise<void>;
}

export interface Persistence {
  readonly type: "LOCAL" | "SESSION" | "NONE";
  readonly store: () => KeyValueStore;
}

export const localPersistence: Persistence = { type: "LOCAL", store: () => new StorageStore() };
export const sessionPersistence: Persistence = { type: "SESSION", store: () => new MemoryStore() };
export const inMemoryPersistence: Persistence = { type: "NONE", store: () => new MemoryStore() };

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
    displayName: user.displayName,
    photoURL: user.photoURL,
    phoneNumber: user.phoneNumber,
    emailVerified: user.emailVerified,
    tenantId: user.tenantId,
    providerData: user.providerData,
    metadata: user.metadata,
    enrolledFactors: user.enrolledFactors,
  });
}

function providersOf(record: Reply): UserInfo[] {
  return listOf(record, "providerData").flatMap((info) => {
    const providerId = textOf(info, "providerId");
    if (providerId === null) return [];
    const text = (name: string) => textOf(info, name);
    return [
      {
        providerId,
        uid: text("uid") ?? "",
        displayName: text("displayName"),
        email: text("email"),
        phoneNumber: text("phoneNumber"),
        photoURL: text("photoURL"),
      },
    ];
  });
}

function storedFactors(record: Reply): MultiFactorInfo[] {
  return listOf(record, "enrolledFactors").flatMap((factor): MultiFactorInfo[] => {
    const uid = textOf(factor, "uid");
    if (uid === null) return [];
    const displayName = textOf(factor, "displayName");
    const enrollmentTime = textOf(factor, "enrollmentTime") ?? "";
    const phoneNumber = textOf(factor, "phoneNumber");
    if (factor.factorId === "totp") return [{ uid, displayName, enrollmentTime, factorId: "totp" }];
    return phoneNumber === null ? [] : [{ uid, displayName, enrollmentTime, factorId: "phone", phoneNumber }];
  });
}

function metadataOf(record: Reply): UserMetadata {
  const stored = typeof record.metadata === "object" && record.metadata !== null ? (record.metadata as Reply) : {};
  return {
    creationTime: textOf(stored, "creationTime") ?? undefined,
    lastSignInTime: textOf(stored, "lastSignInTime") ?? undefined,
  };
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
    displayName: string("displayName"),
    photoURL: string("photoURL"),
    phoneNumber: string("phoneNumber"),
    emailVerified: record.emailVerified === true,
    tenantId: string("tenantId"),
    providerData: providersOf(record),
    metadata: metadataOf(record),
    enrolledFactors: storedFactors(record),
    uid,
    email: string("email"),
    isAnonymous: record.isAnonymous,
    idToken,
    refreshToken,
    expiresAtMs,
    nextRefreshAtMs,
  };
}