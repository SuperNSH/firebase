import { CODES, FirebaseError, getApp, requestText, toFirebaseError } from "../core";
import type { FirebaseApp, FirebaseTier } from "../core";

import { INSTALLATIONS_CODES, replyError } from "./error";
import { generateFid } from "./fid";
import {
  decodeInstallation,
  encodeInstallation,
  storeKey,
  StorageStore,
} from "./store";
import type { KeyValueStore, StoredInstallation } from "./store";
import {
  GET_ID,
  GET_TOKEN,
  parseRegisterReply,
  parseTokenReply,
  registerRequest,
  tokenRequest,
} from "./wire";

export { INSTALLATIONS_CODES, replyError } from "./error";
export {
  MemoryStore,
  StorageStore,
  storeKey,
  encodeInstallation,
  decodeInstallation,
} from "./store";
export type { KeyValueStore, StoredInstallation } from "./store";
export { VALID_FID_PATTERN, generateFid, isValidFid } from "./fid";
export {
  GET_ID,
  GET_TOKEN,
  INSTALLATIONS_API_URL,
  INTERNAL_AUTH_VERSION,
  SDK_VERSION,
  installationsEndpoint,
  parseRegisterReply,
  parseTokenReply,
  registerRequest,
  tokenRequest,
} from "./wire";
export type { AuthToken, RegisterReply, WireRequest } from "./wire";

export const TOKEN_EXPIRATION_BUFFER_MS = 60 * 60 * 1000;

export class Installations {
  private readonly app: FirebaseApp;
  private readonly store: KeyValueStore;
  private readonly tier: FirebaseTier;
  private readonly ready: Promise<void>;
  private stored: StoredInstallation | null = null;
  private cached: { token: string; expiresAtMs: number } | null = null;
  private registering = false;

  constructor(
    app: FirebaseApp,
    store: KeyValueStore = new StorageStore(),
    tier: FirebaseTier = app.tier,
  ) {
    this.app = app;
    this.store = store;
    this.tier = tier;
    this.ready = this.restore();
  }

  restored(): Promise<void> {
    return this.ready;
  }

  async restore(): Promise<void> {
    const text = await this.store.get(storeKey(this.app.name));
    this.stored = text === null ? null : decodeInstallation(text);
  }

  id(): string | null {
    return this.stored?.fid ?? null;
  }

  refreshToken(): string | null {
    return this.stored?.refreshToken ?? null;
  }

  async getId(): Promise<string> {
    if (this.tier.kind === "native") {
      return this.callHost(GET_ID, "id", "an id");
    }
    await this.ready;
    if (this.stored !== null) return this.stored.fid;
    return (await this.register()).fid;
  }

  async getToken(forceRefresh = false): Promise<string> {
    if (this.tier.kind === "native") {
      return this.callHost(GET_TOKEN, "token", "a token");
    }
    await this.ready;
    if (this.stored === null) {
      await this.register();
    }
    if (
      !forceRefresh &&
      this.cached !== null &&
      Date.now() < this.cached.expiresAtMs - TOKEN_EXPIRATION_BUFFER_MS
    ) {
      return this.cached.token;
    }
    const stored = this.stored;
    if (stored === null) {
      throw new FirebaseError(
        INSTALLATIONS_CODES.invalidResponse,
        "the registration vanished mid-flight; register again",
      );
    }
    const request = tokenRequest(
      this.app.options.projectId,
      this.app.options.apiKey,
      this.app.options.appId,
      stored.fid,
      stored.refreshToken,
    );
    const response = await requestText(request.url, {
      method: "POST",
      headers: request.headers,
      body: request.body,
    });
    const auth = this.parseReply(
      "Generate Auth Token",
      response.status,
      response.text,
      parseTokenReply,
    );
    this.cached = { token: auth.token, expiresAtMs: Date.now() + auth.expiresInMs };
    return auth.token;
  }

  tokenDue(): boolean {
    return this.cached === null || Date.now() >= this.cached.expiresAtMs - TOKEN_EXPIRATION_BUFFER_MS;
  }

  tokenExpiresAtMs(): number | null {
    return this.cached?.expiresAtMs ?? null;
  }

  private async register(): Promise<StoredInstallation> {
    if (this.registering) {
      throw new FirebaseError(
        INSTALLATIONS_CODES.registerInProgress,
        "an installation registration is already in flight; wait for it",
      );
    }
    this.registering = true;
    try {
      const fid = generateFid();
      const request = registerRequest(
        this.app.options.projectId,
        this.app.options.apiKey,
        this.app.options.appId,
        fid,
      );
      const response = await requestText(request.url, {
        method: "POST",
        headers: request.headers,
        body: request.body,
      });
      const { stored, auth } = this.parseReply(
        "Create Installation",
        response.status,
        response.text,
        (body) => parseRegisterReply(body, fid),
      );
      this.stored = stored;
      await this.store.set(storeKey(this.app.name), encodeInstallation(stored));
      this.cached = { token: auth.token, expiresAtMs: Date.now() + auth.expiresInMs };
      return stored;
    } finally {
      this.registering = false;
    }
  }

  private parseReply<T>(
    requestName: string,
    status: number,
    body: string,
    parse: (body: string) => T,
  ): T {
    if (status < 200 || status >= 300) {
      throw replyError(requestName, status, body);
    }
    return parse(body);
  }

  private async callHost(name: string, field: string, noun: string): Promise<string> {
    let reply: unknown;
    try {
      reply = await this.tier.call(name);
    } catch (error) {
      throw toFirebaseError(error);
    }
    const value = (reply as Record<string, unknown> | null)?.[field];
    if (typeof value !== "string" || value === "") {
      throw new FirebaseError(CODES.hostError, `\`${name}\` answered without ${noun}`);
    }
    return value;
  }
}

const byApp = new Map<string, Installations>();

export function getInstallations(app: FirebaseApp = getApp()): Installations {
  const existing = byApp.get(app.name);
  if (existing) return existing;
  const created = new Installations(app);
  byApp.set(app.name, created);
  return created;
}
