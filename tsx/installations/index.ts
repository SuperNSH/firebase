import {
  CODES,
  FirebaseError,
  getApp,
  isNativeSupported,
  log,
  nativeCallOr,
  nativeOn,
  requestText,
  toFirebaseError,
} from "../core";
import type { FirebaseApp, FirebaseResponse, FirebaseTier, WireCalls } from "../core";

import { INSTALLATIONS_CODES, replyError } from "./error";
import { generateFid } from "./fid";
import { decodeInstallation, encodeInstallation, storeKey, StorageStore } from "./store";
import type { KeyValueStore, StoredInstallation } from "./store";
import {
  DELETE,
  deleteRequest,
  GET_ID,
  GET_TOKEN,
  ID_CHANGED,
  parseRegisterReply,
  parseTokenReply,
  registerRequest,
  tokenRequest,
} from "./wire";
import type { WireRequest } from "./wire";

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
  DELETE,
  GET_ID,
  GET_TOKEN,
  ID_CHANGED,
  INSTALLATIONS_API_URL,
  INTERNAL_AUTH_VERSION,
  SDK_VERSION,
  deleteRequest,
  installationsEndpoint,
  parseRegisterReply,
  parseTokenReply,
  registerRequest,
  tokenRequest,
} from "./wire";
export type { AuthToken, RegisterReply, WireRequest } from "./wire";

export const TOKEN_EXPIRATION_BUFFER_MS = 60 * 60 * 1000;

const GONE_STATUSES = [401, 404];

export type IdChangeCallbackFn = (installationId: string) => void;
export type IdChangeUnsubscribeFn = () => void;

type NativeName = Extract<keyof WireCalls, `firebase.installations.${string}`>;

export class Installations {
  readonly app: FirebaseApp;
  private readonly store: KeyValueStore;
  private readonly tier: FirebaseTier | null;
  private readonly ready: Promise<void>;
  private readonly listeners = new Set<IdChangeCallbackFn>();
  private stored: StoredInstallation | null = null;
  private cached: { token: string; expiresAtMs: number } | null = null;
  private registration: Promise<StoredInstallation> | null = null;
  private minting: Promise<string> | null = null;

  constructor(app: FirebaseApp, store: KeyValueStore = new StorageStore(), tier: FirebaseTier | null = null) {
    this.app = app;
    this.store = store;
    this.tier = tier;
    this.ready = this.restore();
  }

  restored(): Promise<void> {
    return this.ready;
  }

  async restore(): Promise<void> {
    try {
      const text = await this.store.get(storeKey(this.app.name));
      this.stored = text === null ? null : decodeInstallation(text);
    } catch {
      log("warn", "installations", "the stored installation could not be read; a new one is registered");
    }
  }

  id(): string | null {
    return this.stored?.fid ?? null;
  }

  refreshToken(): string | null {
    return this.stored?.refreshToken ?? null;
  }

  async getId(): Promise<string> {
    const reply = await this.call(GET_ID, this.scope(), async () => ({ id: (await this.registered()).fid }));
    return field(GET_ID, reply, "id", "an id");
  }

  async getToken(forceRefresh = false): Promise<string> {
    const args = forceRefresh ? { ...this.scope(), forceRefresh } : this.scope();
    const reply = await this.call(GET_TOKEN, args, async () => ({ token: await this.localToken(forceRefresh) }));
    return field(GET_TOKEN, reply, "token", "a token");
  }

  async delete(): Promise<void> {
    await this.call(DELETE, this.scope(), () => this.deleteLocal());
  }

  onIdChange(callback: IdChangeCallbackFn): IdChangeUnsubscribeFn {
    const listener: IdChangeCallbackFn = (id) => {
      try {
        callback(id);
      } catch {
        log("error", "installations", "an onIdChange callback threw");
      }
    };
    this.listeners.add(listener);
    const hear = (payload: unknown) => {
      const changed = payload as { app?: unknown; id?: unknown } | null;
      if (changed?.app === this.app.name && typeof changed.id === "string") listener(changed.id);
    };
    const off = this.tier ? this.tier.on(ID_CHANGED, hear) : nativeOn(ID_CHANGED, hear);
    return () => {
      this.listeners.delete(listener);
      off();
    };
  }

  tokenDue(): boolean {
    return this.cached === null || Date.now() >= this.cached.expiresAtMs - TOKEN_EXPIRATION_BUFFER_MS;
  }

  tokenExpiresAtMs(): number | null {
    return this.cached?.expiresAtMs ?? null;
  }

  private scope(): { app?: string } {
    return this.app.name === "[DEFAULT]" ? {} : { app: this.app.name };
  }

  private async call<N extends NativeName, T>(
    name: N,
    args: WireCalls[N]["args"],
    pure: () => Promise<T>,
  ): Promise<unknown> {
    const { tier } = this;
    if (tier === null) return nativeCallOr(name, args, pure);
    if (tier.kind === "pure") return pure();
    try {
      return await tier.call(name, args);
    } catch (error) {
      throw toFirebaseError(error);
    }
  }

  private async hostOwnsTheId(): Promise<boolean> {
    if (this.tier !== null || !(await isNativeSupported(GET_ID))) return false;
    return nativeCallOr(GET_ID, this.scope(), async () => null).then(
      (reply) => reply !== null,
      () => true,
    );
  }

  private async registered(): Promise<StoredInstallation> {
    await this.ready;
    if (this.stored !== null) return this.stored;
    this.registration ??= this.register().finally(() => {
      this.registration = null;
    });
    return this.registration;
  }

  private async register(): Promise<StoredInstallation> {
    const { projectId, apiKey, appId } = this.app.options;
    const fid = generateFid();
    const response = await this.send("POST", registerRequest(projectId, apiKey, appId, fid));
    const { stored, auth } = this.parseReply("Create Installation", response, (body) => parseRegisterReply(body, fid));
    this.stored = stored;
    this.cached = { token: auth.token, expiresAtMs: Date.now() + auth.expiresInMs };
    try {
      await this.store.set(storeKey(this.app.name), encodeInstallation(stored));
    } catch {
      log("warn", "installations", "the installation could not be stored; it ends with this run");
    }
    this.announce(stored.fid);
    return stored;
  }

  private async localToken(forceRefresh: boolean): Promise<string> {
    const stored = await this.registered();
    if (!forceRefresh && this.cached !== null && !this.tokenDue()) return this.cached.token;
    this.minting ??= this.mint(stored).finally(() => {
      this.minting = null;
    });
    return this.minting;
  }

  private async mint(stored: StoredInstallation): Promise<string> {
    const { projectId, apiKey, appId } = this.app.options;
    const response = await this.send(
      "POST",
      tokenRequest(projectId, apiKey, appId, stored.fid, stored.refreshToken),
    );
    if (GONE_STATUSES.includes(response.status)) {
      await this.forget(stored);
      await this.registered();
      if (this.cached !== null) return this.cached.token;
    }
    const auth = this.parseReply("Generate Auth Token", response, parseTokenReply);
    if (this.stored === stored) {
      this.cached = { token: auth.token, expiresAtMs: Date.now() + auth.expiresInMs };
    }
    return auth.token;
  }

  private async deleteLocal(): Promise<void> {
    if (await this.hostOwnsTheId()) {
      throw new FirebaseError(CODES.unavailable, "this host cannot delete its installation");
    }
    await this.ready;
    if (this.registration !== null) {
      throw new FirebaseError(
        INSTALLATIONS_CODES.deletePendingRegistration,
        "an installation that is still registering cannot be deleted",
      );
    }
    const stored = this.stored;
    if (stored === null) return;
    const { projectId, apiKey, appId } = this.app.options;
    const response = await this.send(
      "DELETE",
      deleteRequest(projectId, apiKey, appId, stored.fid, stored.refreshToken),
    );
    if (!response.ok && !GONE_STATUSES.includes(response.status)) {
      throw replyError("Delete Installation", response.status, response.text);
    }
    await this.forget(stored);
  }

  private async forget(stored: StoredInstallation): Promise<void> {
    if (this.stored !== stored) return;
    this.stored = null;
    this.cached = null;
    try {
      await this.store.remove(storeKey(this.app.name));
    } catch {
      log("warn", "installations", "the deleted installation is still in the store");
    }
  }

  private announce(fid: string): void {
    for (const listener of [...this.listeners]) listener(fid);
  }

  private async send(method: string, request: WireRequest): Promise<FirebaseResponse> {
    const headers = { ...(await this.app.requestHeaders()), ...request.headers };
    delete headers["X-Firebase-AppCheck"];
    const attempt = () =>
      requestText(request.url, { method, headers, ...(request.body === "" ? {} : { body: request.body }) });
    const response = await attempt();
    return response.status >= 500 ? attempt() : response;
  }

  private parseReply<T>(requestName: string, response: FirebaseResponse, parse: (body: string) => T): T {
    if (!response.ok) throw replyError(requestName, response.status, response.text);
    return parse(response.text);
  }
}

function field(name: NativeName, reply: unknown, key: string, noun: string): string {
  const value = (reply as Record<string, unknown> | null)?.[key];
  if (typeof value !== "string" || value === "") {
    throw new FirebaseError(CODES.hostError, `\`${name}\` answered without ${noun}`);
  }
  return value;
}

const byApp = new WeakMap<FirebaseApp, Installations>();

export function getInstallations(app: FirebaseApp = getApp()): Installations {
  let installations = byApp.get(app);
  if (!installations) {
    installations = new Installations(app);
    byApp.set(app, installations);
  }
  return installations;
}

export function getId(installations: Installations): Promise<string> {
  return installations.getId();
}

export function getToken(installations: Installations, forceRefresh = false): Promise<string> {
  return installations.getToken(forceRefresh);
}

export function deleteInstallations(installations: Installations): Promise<void> {
  return installations.delete();
}

export function onIdChange(installations: Installations, callback: IdChangeCallbackFn): IdChangeUnsubscribeFn {
  return installations.onIdChange(callback);
}
