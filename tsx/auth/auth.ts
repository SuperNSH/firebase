import { signal } from "nsh";

import { CODES, FirebaseError, log, requestText, toFirebaseError, withDeadline } from "../core";
import type { FirebaseApp } from "../core";
import { OperationType, type OperationName } from "./constants";
import {
  type AuthCredential,
  EmailAuthCredential,
  type ExchangeMode,
  OAuthCredential,
  PhoneAuthCredential,
  toAuthCredential,
} from "./credentials";
import {
  AUTH_CODES,
  authError,
  AuthError,
  type AuthErrorData,
  isSessionLost,
  isSessionRefused,
  wireError,
  wireErrorMessage,
} from "./error";
import { actionOf, canSolve, configOf, withToken } from "./enterprise";
import { attachCredential, attachResolver } from "./failure";
import { MultiFactorResolver } from "./mfa";
import { AuthSettings } from "./settings";
import { decodeSession, encodeSession, type KeyValueStore, storeKey, StorageStore } from "./store";
import {
  type AuthUser,
  type Credential,
  factorsOf,
  profileFromToken,
  Session,
  User,
  type UserActions,
  withAccount,
} from "./user";
import { claimsOf, listOf, parseReply, parseSession, refreshFormBody, type Reply, textOf, uidFromIdToken } from "./wire";

export const REFRESH_MARGIN_MS = 5 * 60 * 1000;

const STORE_TIMEOUT_MS = 10_000;
const LONGEST_TIMER_MS = 2 ** 31 - 1;
const FIRST_RETRY_MS = 30_000;
const LAST_RETRY_MS = 960_000;
const NAMED_BY_TOKEN = new Set(["accounts:lookup", "accounts:update", "accounts:delete"]);
const NOT_SEEN = Symbol("not seen");

export interface AdditionalUserInfo {
  readonly isNewUser: boolean;
  readonly providerId: string | null;
  readonly profile: Record<string, unknown> | null;
  readonly username: string | null;
}

export interface UserCredential {
  readonly user: User;
  readonly providerId: string | null;
  readonly operationType: OperationName;
  readonly additionalUserInfo: AdditionalUserInfo;
  readonly credential: AuthCredential | null;
}

export interface EmulatorConfig {
  readonly protocol: string;
  readonly host: string;
  readonly port: number | null;
  readonly options: { readonly disableWarnings: boolean };
}

export type Unsubscribe = () => void;
export type NextFn<T> = (value: T) => void;
export type NextOrObserver<T> = NextFn<T> | { next?: NextFn<T> | null };

interface Observer {
  key: (user: User | null) => unknown;
  seen: unknown;
  next: NextFn<User | null>;
}

interface Blocker {
  callback: (user: User | null) => void | Promise<void>;
  onAbort?: () => void;
}

const instances = new WeakMap<FirebaseApp, Auth>();

export function authOf(app: FirebaseApp): Auth | undefined {
  return instances.get(app);
}

export class Auth implements UserActions {
  readonly currentUser = signal<User | null>(null);
  readonly settings = new AuthSettings();
  languageCode: string | null = null;
  recaptchaKey: { tenant: string | null; key: string } | null = null;
  tenantId: string | null = null;
  customAuthDomain: string | null;

  readonly app: FirebaseApp;
  private store: KeyValueStore;
  private session: Session | null = null;
  private shown: User | null = null;
  private generation = 0;
  private initialized = false;
  private readonly ready: Promise<void>;
  private saving: Promise<void> = Promise.resolve();
  private notifiedToken: string | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private retryMs = FIRST_RETRY_MS;
  private readonly refreshes = new WeakMap<Session, Promise<void>>();
  private readonly observers = new Set<Observer>();
  private readonly blockers = new Set<Blocker>();
  private emulatorWarningsDisabled = false;

  constructor(app: FirebaseApp, store: KeyValueStore = new StorageStore()) {
    this.app = app;
    this.store = store;
    this.customAuthDomain = app.options.authDomain ?? null;
    instances.set(app, this);
    app.setAuthTokenProvider((forceRefresh) => this.sessionToken(forceRefresh));
    app.onDelete(() => this.dispose());
    this.ready = this.restore().then(() => {
      this.initialized = true;
      this.notifyObservers();
    });
  }

  private get primary(): boolean {
    return instances.get(this.app) === this;
  }

  get name(): string {
    return this.app.name;
  }

  get emulatorConfig(): EmulatorConfig | null {
    const endpoint = this.app.options.emulator?.auth;
    if (!endpoint) return null;
    return {
      protocol: "http",
      host: endpoint.host ?? "127.0.0.1",
      port: endpoint.port,
      options: { disableWarnings: this.emulatorWarningsDisabled },
    };
  }

  useEmulator(url: string, options: { disableWarnings?: boolean } = {}): void {
    const address = /^http:\/\/(\[[^\]]+\]|[^:/?#]+):(\d{1,5})\/?$/.exec(url);
    const port = Number(address?.[2]);
    if (!address || port > 65535) {
      throw authError("invalidEmulatorScheme", "the emulator address must be http://host:port");
    }
    this.emulatorWarningsDisabled = options.disableWarnings === true;
    this.app.connectEmulator("auth", { host: address[1], port });
  }

  authStateReady(): Promise<void> {
    return this.ready;
  }

  async restore(): Promise<void> {
    const generation = this.generation;
    let text: string | null = null;
    try {
      text = await withDeadline("the auth store", STORE_TIMEOUT_MS, undefined, async () =>
        this.store.get(storeKey(this.app.name)),
      );
    } catch {
      log("warn", "auth", "the saved session could not be read; starting signed out");
    }
    if (this.generation !== generation) return;
    const record = text === null ? null : decodeSession(text);
    this.show(record === null ? null : new Session(record));
  }

  async createUserWithEmailAndPassword(email: string, password: string): Promise<User> {
    return (await this.createAccount(email, password)).user;
  }

  async signInWithEmailAndPassword(email: string, password: string): Promise<User> {
    return (await this.signIn(new EmailAuthCredential("password", email, password))).user;
  }

  async signInAnonymously(): Promise<User> {
    return (await this.signInAnonymous()).user;
  }

  async signInWithCustomToken(token: string): Promise<User> {
    return (await this.signIn(toAuthCredential({ kind: "custom-token", token }))).user;
  }

  async signInWithCredential(credential: Credential | AuthCredential): Promise<User> {
    return (await this.signIn(toAuthCredential(credential))).user;
  }

  refreshDue(): boolean {
    const user = this.currentUser();
    return user !== null && Date.now() >= user.nextRefreshAtMs;
  }

  nextRefreshAtMs(): number | null {
    return this.currentUser()?.nextRefreshAtMs ?? null;
  }

  async refreshNow(): Promise<User> {
    const session = this.session;
    if (session === null) throw authError("noCurrentUser", "no user is signed in; nothing to refresh");
    await this.refresh(session);
    return this.userOf(session);
  }

  async signOut(): Promise<void> {
    await this.permit(null);
    this.show(null);
    await this.save();
  }

  onAuthStateChanged(next: NextOrObserver<User | null>): Unsubscribe {
    return this.observe((user) => user?.uid ?? null, next);
  }

  onIdTokenChanged(next: NextOrObserver<User | null>): Unsubscribe {
    return this.observe((user) => user?.idToken ?? null, next);
  }

  onUserChanged(next: NextOrObserver<User | null>): Unsubscribe {
    return this.observe((user) => user, next);
  }

  beforeAuthStateChanged(callback: Blocker["callback"], onAbort?: () => void): Unsubscribe {
    const blocker = { callback, onAbort };
    this.blockers.add(blocker);
    return () => {
      this.blockers.delete(blocker);
    };
  }

  async updateCurrentUser(user: User | null): Promise<void> {
    if (user === null) return this.signOut();
    this.checkTenant(user.tenantId);
    const session = this.sessionOf(user);
    await this.permit(this.userOf(session));
    this.show(session);
    await this.save();
  }

  async setStore(store: KeyValueStore): Promise<void> {
    await this.ready;
    await this.saving;
    const previous = this.store;
    this.store = store;
    await this.save();
    if (previous === store) return;
    try {
      await withDeadline("the auth store", STORE_TIMEOUT_MS, undefined, async () =>
        previous.remove(storeKey(this.app.name)),
      );
    } catch {
      log("warn", "auth", "the previous store still holds a session");
    }
  }

  async useUserAccessGroup(group: string | null): Promise<void> {
    const { store } = this;
    if (!store.setAccessGroup) {
      throw new FirebaseError(CODES.unavailable, "this persistence has no access groups");
    }
    await this.ready;
    await this.saving;
    await withDeadline("the auth store", STORE_TIMEOUT_MS, undefined, async () => store.setAccessGroup?.(group));
    await this.restore();
  }

  idTokenOf(user: AuthUser, forceRefresh: boolean): Promise<string> {
    return this.freshToken(this.sessionOf(user), forceRefresh);
  }

  async reloadUser(user: AuthUser): Promise<void> {
    const session = this.sessionOf(user);
    await this.lookup(session);
    await this.changed(session);
  }

  async deleteUser(user: AuthUser): Promise<void> {
    const session = this.sessionOf(user);
    await this.userPost(session, "accounts:delete", {});
    await this.lose(session);
  }

  async createAccount(email: string, password: string): Promise<UserCredential> {
    requireText(email, "email");
    requireText(password, "password");
    const reply = await this.post("accounts:signUp", { email, password, returnSecureToken: true });
    return this.finishSignIn(reply, null, false);
  }

  async signInAnonymous(): Promise<UserCredential> {
    await this.ready;
    if (this.session?.record.isAnonymous) {
      return {
        user: this.userOf(this.session),
        providerId: null,
        operationType: OperationType.SIGN_IN,
        additionalUserInfo: { isNewUser: false, providerId: null, profile: null, username: null },
        credential: null,
      };
    }
    const reply = await this.post("accounts:signUp", { returnSecureToken: true });
    return this.finishSignIn(reply, null, true);
  }

  async signIn(credential: AuthCredential): Promise<UserCredential> {
    if (credential instanceof EmailAuthCredential && credential.signInMethod === "emailLink") {
      this.checkTenant(credential.tenantId);
    }
    return this.finishSignIn(await this.exchange(credential, "signIn", null), credential, false);
  }

  async link(user: AuthUser, credential: AuthCredential, mode: "link" | "update" = "link"): Promise<UserCredential> {
    const session = this.sessionOf(user);
    const linked = session.record.providerData.some((info) => info.providerId === credential.providerId);
    if (linked && mode === "link") {
      throw authError("providerAlreadyLinked", `the account already has the provider ${credential.providerId}`);
    }
    const reply = await this.exchange(credential, mode, session);
    await this.take(session, reply);
    return this.credentialFor(OperationType.LINK, session, reply, credential);
  }

  async reauthenticate(user: AuthUser, credential: AuthCredential): Promise<UserCredential> {
    const session = this.sessionOf(user);
    let reply: Reply;
    try {
      reply = await this.exchange(credential, "reauthenticate", session);
    } catch (error) {
      if (toFirebaseError(error).code !== AUTH_CODES.userNotFound) throw error;
      throw authError("userMismatch", "that credential belongs to another account");
    }
    if (textOf(reply, "idToken") === null) throw authError("invalidResponse", "the reply has no usable idToken");
    await this.take(session, reply);
    return this.credentialFor(OperationType.REAUTHENTICATE, session, reply, credential);
  }

  async updateAccount(user: AuthUser, changes: Reply): Promise<void> {
    const session = this.sessionOf(user);
    await this.take(session, await this.userPost(session, "accounts:update", { ...changes, returnSecureToken: true }));
  }

  async takeTokens(user: AuthUser, reply: Reply): Promise<void> {
    await this.take(this.sessionOf(user), reply);
  }

  async userPost(of: AuthUser | Session, operation: string, body: Reply, version = "v1"): Promise<Reply> {
    const session = of instanceof Session ? of : this.sessionOf(of);
    const idToken = await this.freshToken(session, false);
    try {
      return await this.post(operation, { ...body, idToken }, version);
    } catch (error) {
      if (isSessionRefused(toFirebaseError(error).code)) await this.lose(session);
      throw error;
    }
  }

  async post(operation: string, body: Reply, version = "v1"): Promise<Reply> {
    const tenant = typeof body.idToken === "string" ? tenantOf(body.idToken) : this.tenantId;
    const named = tenant !== null && !NAMED_BY_TOKEN.has(operation) ? { tenantId: tenant } : {};
    const full: Reply = { ...named, ...body };
    const url = this.identityUrl(version, operation);
    const send = (sent: Reply) =>
      this.send(url, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(sent) });
    const action = actionOf(operation, full);
    if (action === null) return send(full);
    const known = this.recaptchaKey?.tenant === this.tenantId ? this.recaptchaKey.key : null;
    if (known !== null) return send(await withToken(full, known, action));
    try {
      return await send(full);
    } catch (error) {
      if (toFirebaseError(error).code !== AUTH_CODES.missingRecaptchaToken || !(await canSolve())) throw error;
      const { siteKey } = await this.recaptchaConfig();
      if (siteKey === null) throw error;
      const proven = await withToken(full, siteKey, action);
      this.recaptchaKey = { tenant: this.tenantId, key: siteKey };
      return send(proven);
    }
  }

  async recaptchaConfig() {
    const query = { clientType: "CLIENT_TYPE_WEB", version: "RECAPTCHA_ENTERPRISE" };
    return configOf(await this.get("recaptchaConfig", query, "v2"));
  }

  async get(operation: string, query: Record<string, string> = {}, version = "v1"): Promise<Reply> {
    const tenant: Record<string, string> = this.tenantId === null ? {} : { tenantId: this.tenantId };
    const fields = Object.entries({ ...query, ...tenant });
    const extra = fields.map(([name, value]) => `&${name}=${encodeURIComponent(value)}`).join("");
    return this.send(this.identityUrl(version, operation) + extra, { method: "GET", headers: {} });
  }

  private identityUrl(version: string, operation: string): string {
    const key = encodeURIComponent(this.app.options.apiKey);
    return `${this.app.serviceUrl("identityToolkit")}/${version}/${operation}?key=${key}`;
  }

  private async send(
    url: string,
    init: { method: string; headers: Record<string, string>; body?: string },
  ): Promise<Reply> {
    const headers = { ...(await this.app.requestHeaders()), ...init.headers };
    if (this.languageCode !== null) headers["X-Firebase-Locale"] = this.languageCode;
    const { status, text } = await requestText(url, { ...init, headers });
    if (status >= 200 && status < 300) return parseReply(text);
    const wire = wireErrorMessage(text);
    if (wire !== null) throw wireError(status, wire);
    if (status >= 500) throw authError("internalError", `the auth server failed (HTTP ${status})`);
    throw authError("requestFailed", `the server replied ${status} without an error message`);
  }

  private async exchange(credential: AuthCredential, mode: ExchangeMode, session: Session | null): Promise<Reply> {
    const joins = session !== null && (mode === "link" || mode === "update");
    const { operation, body } = credential.exchange(mode, joins ? await this.freshToken(session, false) : null);
    let reply: Reply;
    try {
      reply = await this.post(operation, body);
    } catch (error) {
      throw this.carrying(toFirebaseError(error), credential, {});
    }
    if (textOf(reply, "idToken") === null) this.refuse(reply, credential, mode, session);
    return reply;
  }

  private refuse(reply: Reply, credential: AuthCredential, mode: ExchangeMode, session: Session | null): void {
    const email = textOf(reply, "email") ?? undefined;
    const phoneNumber = textOf(reply, "phoneNumber") ?? undefined;
    const pending = textOf(reply, "mfaPendingCredential");
    if (pending !== null) throw this.secondFactorNeeded(reply, pending, credential, mode, session);
    const wire = textOf(reply, "errorMessage");
    if (wire !== null) throw this.carrying(wireError(400, wire), idpCredential(reply, credential) ?? credential, { email });
    if (reply.needConfirmation === true) {
      const error = authError(
        "accountExistsWithDifferentCredential",
        "an account with that email signs in another way; sign in that way and link this credential",
      );
      throw this.carrying(error, idpCredential(reply, credential) ?? credential, { email });
    }
    const proof = textOf(reply, "temporaryProof");
    if (proof !== null && phoneNumber !== undefined) {
      const error = authError("credentialAlreadyInUse", "that phone number belongs to another account");
      throw this.carrying(error, new PhoneAuthCredential("", "", phoneNumber, proof), { phoneNumber });
    }
  }

  private carrying(
    error: FirebaseError,
    credential: AuthCredential | null,
    data: Partial<AuthErrorData>,
  ): FirebaseError {
    if (!error.code.startsWith("auth/")) return error;
    const bare = error.message.slice(error.code.length + 2);
    const customData: AuthErrorData = { appName: this.app.name, ...data };
    if (this.tenantId !== null) customData.tenantId = this.tenantId;
    return attachCredential(new AuthError(error.code, bare, customData), credential);
  }

  private secondFactorNeeded(
    reply: Reply,
    pending: string,
    credential: AuthCredential,
    mode: ExchangeMode,
    session: Session | null,
  ): FirebaseError {
    const operationType = mode === "reauthenticate" ? OperationType.REAUTHENTICATE : OperationType.SIGN_IN;
    const error = authError("multiFactorAuthRequired", "this account needs a second factor to sign in");
    const email = textOf(reply, "email") ?? undefined;
    const tagged = this.carrying(error, credential, { operationType, email });
    const resolver = new MultiFactorResolver(this, factorsOf(listOf(reply, "mfaInfo")), pending, async (tokens) => {
      const proven = { ...reply, ...tokens };
      if (operationType === OperationType.SIGN_IN || session === null) {
        return this.finishSignIn(proven, credential, false);
      }
      await this.take(session, proven);
      return this.credentialFor(OperationType.REAUTHENTICATE, session, proven, credential);
    });
    return attachResolver(tagged, resolver);
  }

  private async finishSignIn(
    reply: Reply,
    credential: AuthCredential | null,
    isAnonymous: boolean,
  ): Promise<UserCredential> {
    const session = new Session(this.recordOf(reply, isAnonymous));
    this.checkTenant(session.record.tenantId);
    await this.describe(session);
    await this.permit(this.userOf(session));
    this.show(session);
    await this.save();
    return this.credentialFor(OperationType.SIGN_IN, session, reply, credential);
  }

  private credentialFor(
    operationType: OperationName,
    session: Session,
    reply: Reply,
    credential: AuthCredential | null,
  ): UserCredential {
    return {
      user: this.userOf(session),
      providerId: textOf(reply, "providerId") ?? (textOf(reply, "phoneNumber") === null ? null : "phone"),
      operationType,
      additionalUserInfo: additionalInfo(reply, session.record.idToken),
      credential: idpCredential(reply, credential) ?? credential,
    };
  }

  private recordOf(reply: Reply, isAnonymous: boolean): AuthUser {
    const session = parseSession(reply);
    const uid = session.localId ?? uidFromIdToken(session.idToken);
    if (uid === null) {
      throw authError("invalidResponse", "neither the reply nor the idToken names the user");
    }
    const profile = profileFromToken(session.idToken);
    return {
      ...profile,
      uid,
      email: session.email ?? profile.email,
      displayName: textOf(reply, "displayName") ?? profile.displayName,
      photoURL: textOf(reply, "photoUrl") ?? profile.photoURL,
      phoneNumber: textOf(reply, "phoneNumber") ?? profile.phoneNumber,
      tenantId: textOf(reply, "tenantId") ?? profile.tenantId,
      isAnonymous,
      ...this.tokensOf(session),
    };
  }

  private tokensOf(session: { idToken: string; refreshToken: string; expiresInSecs: number }) {
    const expiresAtMs = Date.now() + session.expiresInSecs * 1000;
    return {
      idToken: session.idToken,
      refreshToken: session.refreshToken,
      expiresAtMs,
      nextRefreshAtMs: Math.max(0, expiresAtMs - REFRESH_MARGIN_MS),
    };
  }

  private async take(session: Session, reply: Reply): Promise<void> {
    if (textOf(reply, "idToken") !== null) {
      const tokens = parseSession(reply);
      const uid = tokens.localId ?? uidFromIdToken(tokens.idToken);
      if (uid !== session.record.uid) throw authError("userMismatch", "that credential belongs to another account");
      const kept = { ...tokens, refreshToken: tokens.refreshToken || session.record.refreshToken };
      session.record = { ...session.record, ...this.tokensOf(kept) };
    }
    await this.describe(session);
    await this.changed(session);
  }

  private async describe(session: Session): Promise<void> {
    try {
      await this.lookup(session);
    } catch (error) {
      const { code } = toFirebaseError(error);
      if (isSessionRefused(code)) throw error;
      log("warn", "auth", `the account could not be read: ${code}`);
    }
  }

  private async lookup(session: Session): Promise<void> {
    let reply: Reply;
    try {
      reply = await this.userPost(session, "accounts:lookup", {});
    } catch (error) {
      if (toFirebaseError(error).code === AUTH_CODES.userNotFound) await this.lose(session);
      throw error;
    }
    const account = listOf(reply, "users")[0];
    if (account === undefined) throw authError("invalidResponse", "the reply names no account");
    session.record = withAccount(session.record, account);
  }

  private sessionOf(user: AuthUser): Session {
    if (user instanceof User && user.auth === this) return user.session;
    if (this.session !== null && this.session.record.uid === user.uid) return this.session;
    return new Session(user instanceof User ? user.session.record : { ...user });
  }

  private userOf(session: Session): User {
    const shown = this.session === session ? this.shown : null;
    return shown ?? new User(this, session);
  }

  private show(session: Session | null): void {
    this.generation += 1;
    this.session = session;
    this.retryMs = FIRST_RETRY_MS;
    this.announce();
  }

  private async changed(session: Session): Promise<void> {
    if (this.session !== session) return;
    this.announce();
    await this.save();
  }

  private announce(): void {
    this.shown = this.session === null ? null : new User(this, this.session);
    this.currentUser.set(this.shown);
    this.schedule();
    const token = this.session?.record.idToken ?? null;
    if (this.primary && token !== this.notifiedToken) {
      this.notifiedToken = token;
      try {
        this.app.notifyAuthTokenChanged(token);
      } catch {
        log("error", "auth", "an auth token listener threw");
      }
    }
    this.notifyObservers();
  }

  private observe(key: Observer["key"], next: NextOrObserver<User | null>): Unsubscribe {
    const call = typeof next === "function" ? next : (user: User | null) => next.next?.(user);
    const observer: Observer = { key, seen: NOT_SEEN, next: call };
    this.observers.add(observer);
    void this.ready.then(() => this.notify(observer));
    return () => {
      this.observers.delete(observer);
    };
  }

  private notifyObservers(): void {
    for (const observer of [...this.observers]) this.notify(observer);
  }

  private notify(observer: Observer): void {
    if (!this.initialized || !this.observers.has(observer)) return;
    const user = this.shown;
    const key = observer.key(user);
    if (key === observer.seen) return;
    observer.seen = key;
    try {
      observer.next(user);
    } catch {
      log("error", "auth", "an auth state listener threw");
    }
  }

  private async permit(next: User | null): Promise<void> {
    if ((next?.uid ?? null) === (this.session?.record.uid ?? null)) return;
    const passed: Blocker[] = [];
    for (const blocker of [...this.blockers]) {
      try {
        await blocker.callback(next);
        passed.unshift(blocker);
      } catch {
        for (const { onAbort } of passed) {
          try {
            onAbort?.();
          } catch {
            log("error", "auth", "a beforeAuthStateChanged abort callback threw");
          }
        }
        throw authError("loginBlocked", "a beforeAuthStateChanged callback refused the change");
      }
    }
  }

  private checkTenant(tenantId: string | null): void {
    if (this.tenantId !== null && tenantId !== this.tenantId) {
      throw authError("tenantIdMismatch", "that user belongs to another tenant");
    }
  }

  private async lose(session: Session): Promise<void> {
    if (this.session !== session) return;
    this.show(null);
    await this.save();
  }

  private save(): Promise<void> {
    this.saving = this.saving.then(() => this.write());
    return this.saving;
  }

  private async write(): Promise<void> {
    const key = storeKey(this.app.name);
    const { store, session } = this;
    try {
      await withDeadline("the auth store", STORE_TIMEOUT_MS, undefined, async () =>
        session === null ? store.remove(key) : store.set(key, encodeSession(session.record)),
      );
    } catch {
      log("warn", "auth", "the session could not be saved; it lasts until the app closes");
    }
  }

  private async sessionToken(forceRefresh: boolean): Promise<string | null> {
    await this.ready;
    return this.session === null ? null : this.freshToken(this.session, forceRefresh);
  }

  private async freshToken(session: Session, forceRefresh: boolean): Promise<string> {
    if (!forceRefresh && Date.now() < session.record.nextRefreshAtMs) return session.record.idToken;
    try {
      await this.refresh(session);
    } catch (error) {
      const { code } = toFirebaseError(error);
      const offline = code === CODES.network || code === CODES.timeout;
      if (forceRefresh || !offline || Date.now() >= session.record.expiresAtMs) throw error;
    }
    return session.record.idToken;
  }

  private refresh(session: Session): Promise<void> {
    const running = this.refreshes.get(session);
    if (running) return running;
    const started = this.refreshOnce(session).finally(() => this.refreshes.delete(session));
    this.refreshes.set(session, started);
    return started;
  }

  private async refreshOnce(session: Session): Promise<void> {
    const sent = session.record.refreshToken;
    let reply: Reply;
    try {
      const key = encodeURIComponent(this.app.options.apiKey);
      reply = await this.send(`${this.app.serviceUrl("secureToken")}/v1/token?key=${key}`, {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: refreshFormBody(sent),
      });
    } catch (error) {
      if (isSessionLost(toFirebaseError(error).code)) await this.lose(session);
      throw error;
    }
    if (session.record.refreshToken !== sent) return;
    const tokens = parseSession(reply, true);
    session.record = {
      ...session.record,
      ...this.tokensOf({ ...tokens, refreshToken: tokens.refreshToken || sent }),
    };
    this.retryMs = FIRST_RETRY_MS;
    await this.changed(session);
  }

  private schedule(): void {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.timer = undefined;
    if (this.session === null || !this.primary) return;
    this.wakeIn(this.session.record.nextRefreshAtMs - Date.now());
  }

  private wakeIn(delayMs: number): void {
    const session = this.session;
    this.timer = setTimeout(
      () => {
        if (session === null || session !== this.session || !this.primary) return;
        if (Date.now() < session.record.nextRefreshAtMs) return this.schedule();
        this.refresh(session).catch(() => {
          if (session !== this.session || !this.primary) return;
          this.wakeIn(this.retryMs);
          this.retryMs = Math.min(this.retryMs * 2, LAST_RETRY_MS);
        });
      },
      Math.min(Math.max(0, delayMs), LONGEST_TIMER_MS),
    );
  }

  private dispose(): void {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.observers.clear();
    this.blockers.clear();
    if (instances.get(this.app) === this) instances.delete(this.app);
  }
}

function requireText(value: string, what: string): void {
  if (value.trim() === "") throw authError("invalidArgument", `${what} is empty`);
}

function tenantOf(idToken: string): string | null {
  const firebase = claimsOf(idToken)?.firebase;
  return typeof firebase === "object" && firebase !== null ? textOf(firebase as Reply, "tenant") : null;
}

function signInProviderOf(idToken: string): string | null {
  const firebase = claimsOf(idToken)?.firebase;
  return typeof firebase === "object" && firebase !== null ? textOf(firebase as Reply, "sign_in_provider") : null;
}

function idpCredential(reply: Reply, sent: AuthCredential | null): OAuthCredential | null {
  const providerId = textOf(reply, "providerId");
  const text = (name: string) => textOf(reply, name) ?? undefined;
  const idToken = text("oauthIdToken");
  const accessToken = text("oauthAccessToken");
  const pendingToken = text("pendingToken");
  if (providerId === null || !(idToken || accessToken || pendingToken)) return null;
  return new OAuthCredential(providerId, {
    idToken,
    accessToken,
    pendingToken,
    rawNonce: text("nonce"),
    secret: text("oauthTokenSecret"),
    authorizationCode: sent instanceof OAuthCredential ? sent.authorizationCode : undefined,
  });
}

function parsedProfile(raw: string | null): Record<string, unknown> | null {
  if (raw === null) return null;
  try {
    return parseReply(raw);
  } catch {
    return null;
  }
}

function additionalInfo(reply: Reply, idToken: string): AdditionalUserInfo {
  const named = textOf(reply, "providerId");
  const signedInWith = named ?? signInProviderOf(idToken);
  const providerId = signedInWith === "anonymous" || signedInWith === "custom" ? null : signedInWith;
  return {
    isNewUser: reply.isNewUser === true || reply.kind === "identitytoolkit#SignupNewUserResponse",
    providerId,
    profile: parsedProfile(textOf(reply, "rawUserInfo")),
    username: textOf(reply, "screenName"),
  };
}
