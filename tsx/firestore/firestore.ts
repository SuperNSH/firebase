import { Storage } from "nsh";
import { getApp, type FirebaseApp } from "../core/app";
import { FirebaseError, toFirebaseError } from "../core/error";
import { requestText, type FirebaseResponse } from "../core/http";
import { log } from "../core/log";
import { cacheRoom, removeSavedExcept, tokenSubject } from "../core/saved";
import { applyBundle, bundleBytes, LoadBundleTask, type BundleData } from "./bundle";
import { LocalCache, wireDoc, type Overlay, type Unsent } from "./cache";
import { decodeFields } from "./codec";
import type { ViewDoc } from "./engine";
import { Live, type ListenStats } from "./live";
import type { LiveDoc, LiveTarget, QueryTarget } from "./matcher";
import { mockUserToken } from "./mock-token";
import { PipelineSource } from "./pipeline";
import { offline as unreachable } from "./queue";
import { CollectionReference, DocumentReference, Query } from "./reference";
import { liveStored, storedDocument, type StoredDocument } from "./snapshot";
import { collectionState, stateFromWire } from "./structured";
import { runTransaction, type Transaction } from "./transaction";
import type {
  DocumentData,
  EmulatorMockTokenOptions,
  FirestoreSettings,
  OrderByDirection,
  TransactionOptions,
  WhereFilterOp,
} from "./types";
import {
  CANCELLED,
  DEFAULT_DATABASE,
  EMULATOR_BASE,
  encodePath,
  ensureOk,
  failedPrecondition,
  invalidArgument,
  invalidResponse,
  isMissingDocument,
  isObject,
  parseBody,
  parseStream,
  pathFromName,
  splitCollectionPath,
  splitDocPath,
  UNAVAILABLE,
  type WireObject,
} from "./wire";
import { WriteBatch } from "./write";

export const CACHE_SIZE_UNLIMITED = -1;

const MIN_CACHE_BYTES = 1_048_576;
const SAVE_DELAY_MS = 500;
// why: NSH Storage holds 5 MiB for the whole app.
const MAX_SAVED_BYTES = 2 * 1024 * 1024;

export interface CachedDocument {
  stored: StoredDocument | null;
  pending: boolean;
}

export interface DocSnapshot {
  exists: boolean;
  data: DocumentData | null;
}

export interface QueryDoc {
  id: string;
  data: DocumentData;
}

export interface WhereFilter {
  field: string;
  op: WhereFilterOp;
  value: unknown;
}

export interface OrderBy {
  field: string;
  direction?: OrderByDirection;
}

export interface FirestoreQuery {
  collectionPath: string;
  where?: WhereFilter;
  orderBy?: OrderBy[];
  limit?: number;
}

export class Firestore {
  readonly type = "firestore";
  ignoreUndefinedProperties = false;
  indexAutoCreation = false;
  private base: string | null;
  private authToken: string | null = null;
  private gone = false;
  private liveState: Live | null = null;
  private persistence = true;
  private cacheState: LocalCache | null = null;
  private cacheLoad: Promise<LocalCache> | null = null;
  private loadedWithoutUser = false;
  private currentUser: string | null = null;
  private unwatchUser: (() => void) | null = null;
  private cacheLimit = MAX_SAVED_BYTES;
  private storing: Promise<void> = Promise.resolve();
  private saving: ReturnType<typeof setTimeout> | undefined;

  constructor(
    readonly app: FirebaseApp,
    restBase: string | null = null,
    readonly databaseId: string = DEFAULT_DATABASE,
  ) {
    this.base = restBase;
  }

  get restBase(): string {
    return this.base ?? this.defaultBase;
  }

  get databaseName(): string {
    return `projects/${this.app.options.projectId}/databases/${this.databaseId}`;
  }

  get terminated(): boolean {
    return this.gone;
  }

  get persistenceEnabled(): boolean {
    return this.persistence;
  }

  get offline(): boolean {
    return this.liveState !== null && !this.liveState.networkEnabled;
  }

  get user(): string | null {
    return this.currentUser;
  }

  get loadedCache(): LocalCache | null {
    return this.cacheState;
  }

  get live(): Live {
    this.liveState ??= new Live(this);
    return this.liveState;
  }

  enableNetwork(): Promise<void> {
    return this.live.enableNetwork();
  }

  disableNetwork(): Promise<void> {
    return this.live.disableNetwork();
  }

  waitForPendingWrites(): Promise<void> {
    return this.live.waitForPendingWrites();
  }

  onSnapshotsInSync(callback: () => void): () => void {
    return this.live.onSnapshotsInSync(callback);
  }

  listenStats(): ListenStats {
    return this.live.stats();
  }

  doc(path: string): DocumentReference {
    return new DocumentReference(this, splitDocPath(path));
  }

  collection(path: string): CollectionReference {
    return new CollectionReference(this, splitCollectionPath(path));
  }

  collectionGroup(collectionId: string): Query {
    if (!collectionId || collectionId.includes("/")) {
      throw invalidArgument("a collection group is named by one collection id, without a slash");
    }
    return new Query(this, { ...collectionState([collectionId]), allDescendants: true });
  }

  batch(): WriteBatch {
    return new WriteBatch(this);
  }

  runTransaction<T>(
    updateFunction: (transaction: Transaction) => Promise<T>,
    options?: TransactionOptions,
  ): Promise<T> {
    return runTransaction(this, updateFunction, options);
  }

  async settings(settings: FirestoreSettings): Promise<void> {
    this.configure(settings);
  }

  configure(settings: FirestoreSettings): void {
    const { cacheSizeBytes, host, ssl = true, restBase, ignoreUndefinedProperties, persistence, localCache } = settings;
    if (cacheSizeBytes !== undefined) this.setCacheSizeBytes(cacheSizeBytes);
    if (host === "") throw invalidArgument("the host of the settings is empty");
    if (host !== undefined) this.base = `${ssl ? "https" : "http"}://${host}`;
    if (restBase !== undefined) this.base = restBase;
    if (ignoreUndefinedProperties !== undefined) this.ignoreUndefinedProperties = ignoreUndefinedProperties;
    const kind = isObject(localCache) ? localCache.kind : undefined;
    if (persistence !== undefined) this.persistence = persistence;
    if (kind === "memory" || kind === "persistent") this.persistence = kind === "persistent";
  }

  setCacheSizeBytes(bytes: number): void {
    const unlimited = bytes === CACHE_SIZE_UNLIMITED;
    if (!unlimited && !(bytes >= MIN_CACHE_BYTES)) {
      throw invalidArgument(`cacheSizeBytes must be at least ${MIN_CACHE_BYTES}`);
    }
    if (!unlimited && bytes > MAX_SAVED_BYTES) log("warn", "firestore", "the cache on this device never grows past 2 MiB");
    this.cacheLimit = unlimited ? MAX_SAVED_BYTES : Math.min(bytes, MAX_SAVED_BYTES);
  }

  pipeline(): PipelineSource {
    return new PipelineSource(this);
  }

  loadBundle(data: BundleData): LoadBundleTask {
    return new LoadBundleTask(async (report) => {
      this.assertRunning();
      const bytes = await bundleBytes(data);
      const progress = applyBundle(await this.localCache(), bytes, report);
      this.scheduleSave();
      return progress;
    });
  }

  async namedQuery(name: string): Promise<Query | null> {
    this.assertRunning();
    const record = (await this.localCache()).namedQuery(name);
    if (!record) return null;
    const parent = record.parent.split("/").slice(5);
    return new Query(this, stateFromWire(parent, record.query, record.limitToLast));
  }

  async clearPersistence(): Promise<void> {
    if (!this.gone && (this.liveState !== null || this.cacheLoad !== null)) {
      throw failedPrecondition("clearPersistence needs a Firestore that is terminated or not used yet");
    }
    clearTimeout(this.saving);
    this.saving = undefined;
    this.cacheState?.clear();
    this.cacheState = null;
    this.cacheLoad = null;
    const scope = this.storageScope;
    if (scope === null) return;
    await this.store("the saved cache could not be removed", async () => {
      await Storage.removeItem(`nsh.firebase.firestore.${scope}`);
      await removeSavedExcept(`nsh.firebase.firestore.${scope}.user.`, "");
      await removeSavedExcept(`nsh.firebase.firestore-writes.${scope}.user.`, "");
    });
  }

  localCache(): Promise<LocalCache> {
    this.cacheLoad ??= this.loadCache();
    return this.cacheLoad;
  }

  followUser(): void {
    this.watchUser();
    const user = this.knownUser();
    if (user !== null) this.setUser(user);
  }

  async settleUser(): Promise<void> {
    this.followUser();
    if (this.knownUser() !== null) return;
    try {
      this.setUser(tokenSubject(await this.app.authToken()));
    } catch {
      return;
    }
  }

  loadedDocs(target: LiveTarget): LiveDoc[] | null {
    const cache = this.cacheState;
    if (cache === null) return null;
    if ("document" in target) {
      const doc = cache.lookup(target.document);
      return doc ? [doc] : [];
    }
    return cache.query(target).docs;
  }

  saveWrites(): Promise<void> {
    const scope = this.storageScope;
    const cache = this.cacheState;
    const user = this.currentUser;
    if (scope === null || user === null || cache === null) return this.storing;
    return this.put(`nsh.firebase.firestore-writes.${scope}.user.${user}`, cache.writesText());
  }

  forgetUnsent(user: string, key: string): void {
    const scope = this.storageScope;
    if (scope === null) return;
    const writesKey = `nsh.firebase.firestore-writes.${scope}.user.${user}`;
    void this.store("the cache could not be saved on this device", async () => {
      const text = await Storage.getItem(writesKey);
      if (text === null) return;
      const cache = new LocalCache(this.databaseName);
      cache.restoreWrites(JSON.parse(text));
      cache.keepUnsent(cache.takeUnsent().filter(([, meta]) => meta.key !== key));
      const kept = cache.writesText();
      if (kept === null) await Storage.removeItem(writesKey);
      else await Storage.setItem(writesKey, kept);
    });
  }

  private knownUser(): string | null {
    if (this.authToken !== null) return tokenSubject(this.authToken);
    const announced = this.app.announcedAuthToken();
    return announced === undefined ? null : tokenSubject(announced);
  }

  private watchUser(): void {
    if (this.gone || this.unwatchUser !== null) return;
    this.unwatchUser = this.app.onAuthTokenChanged(() => this.followUser());
  }

  private setUser(user: string): void {
    const previous = this.currentUser;
    if (previous === user) return;
    this.currentUser = user;
    if (previous === null) {
      if (this.loadedWithoutUser) this.reload(this.cacheState);
      return;
    }
    const held = this.cacheState;
    this.cacheState = null;
    this.cacheLoad = null;
    clearTimeout(this.saving);
    this.saving = undefined;
    const scope = this.storageScope;
    if (scope !== null) {
      if (held) void this.put(`nsh.firebase.firestore-writes.${scope}.user.${previous}`, held.writesText());
      void this.store("the saved cache could not be removed", () =>
        removeSavedExcept(`nsh.firebase.firestore.${scope}.user.`, `nsh.firebase.firestore.${scope}.user.${user}`),
      );
    }
    const live = this.liveState;
    if (live) {
      live.cancelWaiters();
      void Promise.resolve().then(() => live.userChanged());
    }
  }

  private reload(held: LocalCache | null): void {
    this.loadedWithoutUser = false;
    if (!held) return;
    this.cacheState = null;
    this.cacheLoad = this.loadCache().then((cache) => {
      cache.merge(held);
      return cache;
    });
  }

  private store(failure: string, work: () => Promise<unknown>): Promise<void> {
    this.storing = this.storing.then(async () => {
      try {
        await work();
      } catch {
        log("warn", "firestore", failure);
      }
    });
    return this.storing;
  }

  private put(key: string, text: string | null): Promise<void> {
    return this.store("the cache could not be saved on this device", () =>
      text === null ? Storage.removeItem(key) : Storage.setItem(key, text),
    );
  }

  async updateCache(change: (cache: LocalCache) => void): Promise<void> {
    change(await this.localCache());
    this.scheduleSave();
  }

  async cachedDocument(path: string): Promise<CachedDocument | undefined> {
    this.assertRunning();
    this.followUser();
    const read = (await this.localCache()).read(path, this.overlay());
    if (read === undefined) return undefined;
    return { stored: read.doc ? liveStored({ ...read.doc, pending: read.pending }) : null, pending: read.pending };
  }

  async cachedQuery(target: QueryTarget): Promise<ViewDoc[]> {
    this.assertRunning();
    this.followUser();
    const written = this.liveState?.engine.writtenPaths() ?? [];
    return (await this.localCache()).query(target, this.overlay(), written).docs;
  }

  async executePipeline(body: WireObject): Promise<WireObject[]> {
    return this.stream("executePipeline", [], body);
  }

  private overlay(): Overlay {
    const engine = this.liveState?.engine;
    return engine ? (path, doc) => engine.overlay(path, doc) : (_, doc) => ({ doc, pending: false });
  }

  private get storageScope(): string | null {
    if (!this.persistence) return null;
    return `${this.app.name}.${this.restBase}.${this.databaseName}`;
  }

  private async loadCache(): Promise<LocalCache> {
    await this.settleUser();
    const cache = new LocalCache(this.databaseName);
    const scope = this.storageScope;
    const user = this.currentUser;
    if (scope === null || user === null) {
      this.cacheState = cache;
      this.loadedWithoutUser = scope !== null;
      return cache;
    }
    const key = `nsh.firebase.firestore.${scope}.user.${user}`;
    const writesKey = `nsh.firebase.firestore-writes.${scope}.user.${user}`;
    const legacyKey = `nsh.firebase.firestore.${scope}`;
    let migrated = false;
    await this.store("the saved cache could not be read", async () => {
      const current = await Storage.getItem(key);
      const legacy = await Storage.getItem(legacyKey);
      migrated = current === null && legacy !== null;
      const text = current ?? legacy;
      if (text !== null) cache.restore(JSON.parse(text));
      const writes = await Storage.getItem(writesKey);
      if (writes !== null) cache.restoreWrites(JSON.parse(writes));
      if (legacy === null) return;
      if (migrated) {
        const unsent = cache.writesText();
        if (unsent !== null) await Storage.setItem(writesKey, unsent);
        await Storage.setItem(key, cache.documentsText(MAX_SAVED_BYTES));
      }
      await Storage.removeItem(legacyKey);
    });
    if (this.currentUser !== user) return this.loadCache();
    this.cacheState = cache;
    if (cache.hasUnsent && !this.gone) this.live.adopt();
    return cache;
  }

  private scheduleSave(): void {
    if (this.storageScope === null || this.saving !== undefined) return;
    this.saving = setTimeout(() => {
      this.saving = undefined;
      void this.saveCache();
    }, SAVE_DELAY_MS);
  }

  private saveCache(): Promise<void> {
    const scope = this.storageScope;
    const user = this.currentUser;
    const cache = this.cacheState;
    if (scope === null || user === null || cache === null) return this.storing;
    const key = `nsh.firebase.firestore.${scope}.user.${user}`;
    return this.store("the cache could not be saved on this device", async () => {
      await Storage.setItem(key, cache.documentsText(await cacheRoom(key, this.cacheLimit)));
    });
  }

  useEmulator(
    host: string,
    port: number,
    options: { mockUserToken?: EmulatorMockTokenOptions | string } = {},
  ): void {
    const { mockUserToken: user } = options;
    if (user !== undefined) {
      this.authToken = typeof user === "string" ? user : mockUserToken(user, this.app.options.projectId);
    }
    this.base = null;
    this.app.connectEmulator("firestore", { host, port });
    if (user !== undefined) this.followUser();
  }

  async terminate(): Promise<void> {
    this.gone = true;
    this.unwatchUser?.();
    this.unwatchUser = null;
    await this.liveState?.persist();
    this.liveState?.terminate();
    if (this.saving !== undefined) {
      clearTimeout(this.saving);
      this.saving = undefined;
      await this.saveCache();
    }
    await this.storing;
    const known = instances.get(this.app);
    if (known?.get(this.databaseId) === this) known.delete(this.databaseId);
  }

  toJSON(): { app: string; databaseId: string } {
    return { app: this.app.name, databaseId: this.databaseId };
  }

  setAuthToken(token: string | null): void {
    this.authToken = token;
    this.followUser();
  }

  async getDoc(path: string): Promise<DocSnapshot> {
    const segments = splitDocPath(path);
    try {
      return await this.getDocFromServer(segments);
    } catch (thrown) {
      const error = toFirebaseError(thrown);
      if (!unreachable(error)) throw error;
      const cached = await this.cachedDocument(segments.join("/"));
      if (cached === undefined) throw error;
      const { stored } = cached;
      return { exists: stored !== null, data: stored && decodeFields(stored.fields, this) };
    }
  }

  private async getDocFromServer(segments: string[]): Promise<DocSnapshot> {
    const response = await this.request("GET", `/${encodePath(segments)}`);
    if (isMissingDocument(response)) return { exists: false, data: null };
    const document = parseBody(ensureOk(response).text);
    if (!isObject(document)) throw invalidResponse("the server sent a document that is not an object");
    return { exists: true, data: decodeFields(document.fields, this) };
  }

  async setDoc(path: string, data: DocumentData, merge?: boolean): Promise<void> {
    await this.doc(path).set(data, merge ? { merge } : undefined);
  }

  async addDoc(collectionPath: string, data: DocumentData): Promise<string> {
    return (await this.collection(collectionPath).add(data)).id;
  }

  async deleteDoc(path: string): Promise<void> {
    await this.doc(path).delete();
  }

  async runQuery(query: FirestoreQuery): Promise<QueryDoc[]> {
    const { where, orderBy = [], limit } = query;
    let built: Query = this.collection(query.collectionPath);
    if (where) built = built.where(where.field, where.op, where.value);
    for (const order of orderBy) built = built.orderBy(order.field, order.direction);
    if (limit !== undefined) built = built.limit(limit);
    return (await built.get()).docs.map((doc) => ({ id: doc.id, data: doc.data() }));
  }

  async lookup(paths: string[]): Promise<(StoredDocument | null)[]> {
    const names = paths.map((path) => `${this.databaseName}/documents/${path}`);
    const results = await this.stream("batchGet", [], { documents: names });
    const found = new Map<string, StoredDocument | null>();
    for (const result of results) {
      if (typeof result.missing === "string") found.set(result.missing, null);
      if (isObject(result.found)) found.set(String(result.found.name), storedDocument(result.found));
    }
    void this.updateCache((cache) => {
      for (const result of results) {
        if (typeof result.missing === "string") cache.remember(pathFromName(result.missing).join("/"), null);
        if (isObject(result.found)) cache.remember(pathFromName(result.found.name).join("/"), wireDoc(result.found));
      }
    });
    return names.map((name) => {
      const stored = found.get(name);
      if (stored === undefined) throw invalidResponse("the server left out a document it was asked for");
      return stored;
    });
  }

  async runStructuredQuery(parent: string[], structuredQuery: WireObject): Promise<StoredDocument[]> {
    const results = await this.stream("runQuery", parent, { structuredQuery });
    void this.updateCache((cache) => {
      for (const { document } of results) {
        if (isObject(document)) cache.remember(pathFromName(document.name).join("/"), wireDoc(document));
      }
    });
    return results.filter(({ document }) => document !== undefined).map(({ document }) => storedDocument(document));
  }

  async runAggregation(parent: string[], structuredAggregationQuery: WireObject): Promise<WireObject> {
    const results = await this.stream("runAggregationQuery", parent, { structuredAggregationQuery });
    for (const { result } of results) {
      if (isObject(result) && isObject(result.aggregateFields)) return result.aggregateFields;
    }
    throw invalidResponse("the aggregation answered without a result");
  }

  write(writes: WireObject[]): Promise<void> {
    return this.live.write(writes);
  }

  async commit(writes: WireObject[]): Promise<string | null> {
    this.assertRunning();
    if (writes.length === 0) return null;
    return this.commitAs(null, writes, null);
  }

  async commitAs(user: string | null, writes: WireObject[], transaction: string | null): Promise<string | null> {
    this.assertRunning();
    const body: WireObject = transaction === null ? { writes } : { writes, transaction };
    const response = ensureOk(await this.request("POST", ":commit", body, user));
    try {
      const answer: unknown = JSON.parse(response.text);
      return isObject(answer) && typeof answer.commitTime === "string" ? answer.commitTime : null;
    } catch {
      return null;
    }
  }

  async beginTransaction(user: string | null): Promise<string> {
    const response = ensureOk(await this.request("POST", ":beginTransaction", {}, user));
    const answer = parseBody(response.text);
    if (!isObject(answer) || typeof answer.transaction !== "string") {
      throw invalidResponse("the server began a transaction without a name");
    }
    return answer.transaction;
  }

  async updateTimes(names: string[], user: string | null): Promise<WireObject> {
    const times: WireObject = {};
    for (const result of await this.stream("batchGet", [], { documents: names }, user)) {
      if (typeof result.missing === "string") times[result.missing] = null;
      if (isObject(result.found)) times[String(result.found.name)] = result.found.updateTime;
    }
    return times;
  }

  async listenHeaders(forceRefresh: boolean): Promise<Record<string, string>> {
    const headers = await this.app.requestHeaders({ auth: this.authToken ? undefined : "Bearer", forceRefresh });
    if (this.authToken) headers.Authorization = `Bearer ${this.authToken}`;
    headers["google-cloud-resource-prefix"] = this.databaseName;
    headers["x-goog-request-params"] = `database=${encodeURIComponent(this.databaseName)}`;
    return headers;
  }

  private async stream(
    verb: string,
    parent: string[],
    body: WireObject,
    user: string | null = null,
  ): Promise<WireObject[]> {
    const path = parent.length === 0 ? "" : `/${encodePath(parent)}`;
    const response = ensureOk(await this.request("POST", `${path}:${verb}`, body, user));
    return parseStream(verb, response.status, response.text);
  }

  private async request(
    method: string,
    path: string,
    body?: WireObject,
    user: string | null = null,
  ): Promise<FirebaseResponse> {
    this.assertRunning();
    if (this.liveState && !this.liveState.networkEnabled) throw new FirebaseError(UNAVAILABLE, "the network is disabled");
    const { projectId } = this.app.options;
    const base = this.restBase.replace(/\/+$/, "");
    const documents = encodePath(["projects", projectId, "databases", this.databaseId, "documents"]);
    const url = `${base}/v1/${documents}${path}`;
    const send = async (forceRefresh: boolean): Promise<[FirebaseResponse, boolean]> => {
      const headers = await this.app.requestHeaders({
        auth: this.authToken ? undefined : "Bearer",
        forceRefresh,
      });
      const renewable = headers.Authorization !== undefined;
      if (this.authToken) headers.Authorization = `Bearer ${this.authToken}`;
      if (user !== null) {
        const sent = tokenSubject(headers.Authorization?.replace(/^Bearer /, "") ?? null);
        if (sent !== user) {
          if (this.knownUser() === null) this.setUser(sent);
          throw new FirebaseError(CANCELLED, "the signed-in user changed");
        }
      }
      if (body) headers["Content-Type"] = "application/json";
      const response = await requestText(url, { method, headers, body: body && JSON.stringify(body) });
      return [response, renewable];
    };
    const [response, renewable] = await send(false);
    return response.status === 401 && renewable ? (await send(true))[0] : response;
  }

  assertRunning(): void {
    if (this.gone) throw failedPrecondition("the Firestore instance was terminated");
  }

  private get defaultBase(): string {
    const { emulator, projectId } = this.app.options;
    if (!emulator?.firestore && projectId.startsWith("demo-")) return EMULATOR_BASE;
    return this.app.serviceUrl("firestore");
  }
}

const instances = new WeakMap<FirebaseApp, Map<string, Firestore>>();

export function getFirestore(appOrDatabaseId?: FirebaseApp | string, databaseId?: string): Firestore {
  const app = typeof appOrDatabaseId === "object" ? appOrDatabaseId : getApp();
  const id = (typeof appOrDatabaseId === "string" ? appOrDatabaseId : databaseId) ?? DEFAULT_DATABASE;
  const known = instances.get(app) ?? new Map<string, Firestore>();
  instances.set(app, known);
  const firestore = known.get(id) ?? new Firestore(app, null, id);
  known.set(id, firestore);
  return firestore;
}

export function initializeFirestore(app: FirebaseApp, settings: FirestoreSettings, databaseId?: string): Firestore {
  const firestore = getFirestore(app, databaseId);
  firestore.configure(settings);
  return firestore;
}

export function firestore(app: FirebaseApp, settings?: FirestoreSettings): Firestore {
  return settings?.restBase ? new Firestore(app, settings.restBase) : initializeFirestore(app, settings ?? {});
}
