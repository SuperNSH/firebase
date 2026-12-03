import { FirebaseError, getApp, requestText, toFirebaseError } from "../core";
import type { FirebaseApp } from "../core";
import { APP_CHECK_CODES, invalidResponse, needsAttestation, replyError } from "./error";
import { decodeRecord, encodeRecord, storeKey, StorageStore } from "./store";
import type { CachedRecord, KeyValueStore } from "./store";
import { APP_CHECK_BASE, exchangeDebugTokenBody, exchangeDebugTokenUrl, parseTokenReply } from "./wire";

export { APP_CHECK_CODES } from "./error";
export { APP_CHECK_BASE, exchangeDebugTokenUrl } from "./wire";
export { MemoryStore, StorageStore, storeKey } from "./store";
export type { KeyValueStore } from "./store";

export const NATIVE_GET_TOKEN = "firebase.appCheck.getToken";

export interface AppCheckOptions {
  debugToken?: string;
  baseUrl?: string;
}

export interface AppCheckToken {
  token: string;
  expiresAtMs: number | null;
}

export class AppCheck {
  private readonly app: FirebaseApp;
  private readonly store: KeyValueStore;
  private readonly debugToken: string;
  private readonly baseUrl: string;
  private cached: CachedRecord | null = null;
  private readonly restored: Promise<void>;

  constructor(app: FirebaseApp, options: AppCheckOptions = {}, store: KeyValueStore = new StorageStore()) {
    this.app = app;
    this.store = store;
    this.debugToken = options.debugToken ?? "";
    this.baseUrl = options.baseUrl ?? APP_CHECK_BASE;
    this.restored = this.restore();
  }

  async restore(): Promise<void> {
    const text = await this.store.get(storeKey(this.app.name));
    this.cached = text === null ? null : decodeRecord(text);
  }

  async getToken(call: { debug?: boolean } = {}): Promise<AppCheckToken> {
    if (this.app.tier.kind === "native") {
      const reply = (await this.call(NATIVE_GET_TOKEN, {
        debug: call.debug === true,
      })) as { token?: unknown } | null;
      if (typeof reply?.token !== "string" || reply.token === "") {
        throw invalidResponse(`\`${NATIVE_GET_TOKEN}\` answered without a token`);
      }
      return { token: reply.token, expiresAtMs: null };
    }
    if (call.debug !== true) throw needsAttestation();
    if (this.debugToken.trim() === "") {
      throw new FirebaseError(
        APP_CHECK_CODES.invalidArgument,
        "the debug token is empty: register one in the Firebase console and pass it to " +
          "the App Check options",
      );
    }
    await this.restored;
    const now = Date.now();
    if (this.cached !== null && now < this.cached.expiresAtMs) {
      return { token: this.cached.token, expiresAtMs: this.cached.expiresAtMs };
    }
    const response = await requestText(
      exchangeDebugTokenUrl(
        this.baseUrl,
        this.app.options.projectId,
        this.app.options.appId,
        this.app.options.apiKey,
      ),
      { method: "POST", headers: { "Content-Type": "application/json" }, body: exchangeDebugTokenBody(this.debugToken) },
    );
    if (!response.ok) throw replyError(response.status, response.text);
    const reply = parseTokenReply(response.text);
    const expiresAtMs = now + reply.ttlMs;
    const record: CachedRecord = { token: reply.token, expiresAtMs };
    this.cached = record;
    await this.store.set(storeKey(this.app.name), encodeRecord(record));
    return { token: reply.token, expiresAtMs };
  }

  private async call(name: string, args: unknown): Promise<unknown> {
    try {
      return await this.app.tier.call(name, args);
    } catch (error) {
      throw toFirebaseError(error);
    }
  }
}

export function getAppCheck(app: FirebaseApp = getApp(), options: AppCheckOptions = {}): AppCheck {
  return new AppCheck(app, options);
}
