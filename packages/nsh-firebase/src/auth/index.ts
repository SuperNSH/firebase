import { signal } from "nsh";

import { authBaseUrl, CODES, FirebaseError, requestText } from "../core";
import type { FirebaseApp } from "../core";
import { isSessionLost, wireErrorMessage, wireError, AUTH_CODES } from "./error";
import { decodeSession, encodeSession, KeyValueStore, storeKey, StorageStore } from "./store";
import { identityUrl, parseSessionReply, refreshFormBody, refreshUrl, uidFromIdToken } from "./wire";
import type { WireSession } from "./wire";
import type { AuthUser, Credential } from "./user";

export { AUTH_CODES, isSessionLost } from "./error";
export { MemoryStore, StorageStore, storeKey } from "./store";
export type { KeyValueStore } from "./store";
export type { AuthUser, Credential } from "./user";
export { formEncode, identityUrl, refreshUrl, uidFromIdToken } from "./wire";

export const REFRESH_MARGIN_MS = 5 * 60 * 1000;

export class Auth {
  readonly currentUser = signal<AuthUser | null>(null);

  private readonly app: FirebaseApp;
  private readonly store: KeyValueStore;
  private refreshing = false;
  private readonly ready: Promise<void>;

  constructor(app: FirebaseApp, store: KeyValueStore = new StorageStore()) {
    this.app = app;
    this.store = store;
    this.ready = this.restore();
  }

  authStateReady(): Promise<void> {
    return this.ready;
  }

  async restore(): Promise<void> {
    const text = await this.store.get(storeKey(this.app.name));
    this.currentUser.set(text === null ? null : decodeSession(text));
  }

  async createUserWithEmailAndPassword(email: string, password: string): Promise<AuthUser> {
    requireText(email, "email");
    requireText(password, "password");
    const session = await this.postIdentity("accounts:signUp", {
      email,
      password,
      returnSecureToken: true,
    });
    return this.adopt(session, false);
  }

  async signInWithEmailAndPassword(email: string, password: string): Promise<AuthUser> {
    requireText(email, "email");
    requireText(password, "password");
    const session = await this.postIdentity("accounts:signInWithPassword", {
      email,
      password,
      returnSecureToken: true,
    });
    return this.adopt(session, false);
  }

  async signInAnonymously(): Promise<AuthUser> {
    const session = await this.postIdentity("accounts:signUp", { returnSecureToken: true });
    return this.adopt(session, true);
  }

  async signInWithCustomToken(token: string): Promise<AuthUser> {
    requireText(token, "token");
    const session = await this.postIdentity("accounts:signInWithCustomToken", {
      token,
      returnSecureToken: true,
    });
    return this.adopt(session, false);
  }

  async signInWithCredential(credential: Credential): Promise<AuthUser> {
    switch (credential.kind) {
      case "password":
        return this.signInWithEmailAndPassword(credential.email, credential.password);
      case "custom-token":
        return this.signInWithCustomToken(credential.token);
      case "id-token": {
        requireText(credential.idToken, "idToken");
        const session = await this.postIdentity("accounts:verifyCustomToken", {
          token: credential.idToken,
          returnSecureToken: true,
        });
        return this.adopt(session, false);
      }
    }
  }

  refreshDue(): boolean {
    const user = this.currentUser();
    return user !== null && Date.now() >= user.nextRefreshAtMs;
  }

  nextRefreshAtMs(): number | null {
    return this.currentUser()?.nextRefreshAtMs ?? null;
  }

  async refreshNow(): Promise<AuthUser> {
    if (this.refreshing) {
      throw new FirebaseError(
        AUTH_CODES.refreshInProgress,
        "a token refresh is already in flight; wait for it",
      );
    }
    this.refreshing = true;
    try {
      const current = this.currentUser();
      if (current === null) {
        throw new FirebaseError(
          AUTH_CODES.noCurrentUser,
          "no user is signed in; nothing to refresh",
        );
      }
      const base = this.authBaseUrl();
      let session: WireSession;
      try {
        const response = await requestText(refreshUrl(base, this.app.options.apiKey), {
          method: "POST",
          headers: { "Content-Type": "application/x-www-form-urlencoded" },
          body: refreshFormBody(current.refreshToken),
        });
        session = this.parseReply(response.status, response.text, true);
      } catch (error) {
        const err = error instanceof FirebaseError ? error : new FirebaseError(CODES.network, String(error));
        if (isSessionLost(err.code)) {
          this.currentUser.set(null);
          await this.persist(null);
        }
        throw err;
      }
      const now = Date.now();
      const expiresAtMs = now + session.expiresInSecs * 1000;
      const user: AuthUser = {
        uid: session.localId ?? uidFromIdToken(session.idToken) ?? current.uid,
        email: current.email,
        isAnonymous: current.isAnonymous,
        idToken: session.idToken,
        refreshToken: session.refreshToken === "" ? current.refreshToken : session.refreshToken,
        expiresAtMs,
        nextRefreshAtMs: Math.max(0, expiresAtMs - REFRESH_MARGIN_MS),
      };
      this.currentUser.set(user);
      await this.persist(user);
      return user;
    } finally {
      this.refreshing = false;
    }
  }

  async signOut(): Promise<void> {
    this.currentUser.set(null);
    await this.persist(null);
  }

  private async adopt(session: WireSession, isAnonymous: boolean): Promise<AuthUser> {
    const uid = session.localId ?? uidFromIdToken(session.idToken);
    if (uid === null) {
      throw new FirebaseError(
        AUTH_CODES.invalidResponse,
        "neither the reply nor the idToken names the user",
      );
    }
    const now = Date.now();
    const expiresAtMs = now + session.expiresInSecs * 1000;
    const user: AuthUser = {
      uid,
      email: session.email,
      isAnonymous,
      idToken: session.idToken,
      refreshToken: session.refreshToken,
      expiresAtMs,
      nextRefreshAtMs: Math.max(0, expiresAtMs - REFRESH_MARGIN_MS),
    };
    this.currentUser.set(user);
    await this.persist(user);
    return user;
  }

  private async persist(user: AuthUser | null): Promise<void> {
    const key = storeKey(this.app.name);
    if (user === null) {
      await this.store.remove(key);
    } else {
      await this.store.set(key, encodeSession(user));
    }
  }

  private async postIdentity(operation: string, body: Record<string, unknown>): Promise<WireSession> {
    const base = this.authBaseUrl();
    const response = await requestText(identityUrl(base, this.app.options.apiKey, operation), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    return this.parseReply(response.status, response.text, false);
  }

  private parseReply(status: number, text: string, acceptAccessToken: boolean): WireSession {
    if (status < 200 || status >= 300) {
      const wire = wireErrorMessage(text);
      if (wire !== null) throw wireError(status, wire);
      if (status >= 500) {
        throw new FirebaseError(AUTH_CODES.internalError, `the auth server failed (HTTP ${status})`);
      }
      throw new FirebaseError(
        AUTH_CODES.requestFailed,
        `the server replied ${status} without an error message`,
      );
    }
    return parseSessionReply(text, acceptAccessToken);
  }

  private authBaseUrl(): string {
    const base = authBaseUrl(this.app.options);
    if (base === null) {
      throw new FirebaseError(
        CODES.unavailable,
        "auth has no base URL: set authUrl or the auth emulator switch in the app options",
      );
    }
    return base;
  }
}

function requireText(value: string, what: string): void {
  if (value.trim() === "") {
    throw new FirebaseError(AUTH_CODES.invalidArgument, `${what} is empty`);
  }
}
