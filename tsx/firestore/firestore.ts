import { Storage } from "nsh";
import { getApp, type FirebaseApp } from "../core/app";
import { FirebaseError } from "../core/error";
import { requestText, type FirebaseResponse } from "../core/http";
import { log } from "../core/log";
import { applyBundle, bundleBytes, LoadBundleTask, type BundleData } from "./bundle";
import { LocalCache, wireDoc, type Overlay } from "./cache";
import { decodeFields } from "./codec";
import type { ViewDoc } from "./engine";
import { Live, type ListenStats } from "./live";
import type { QueryTarget } from "./matcher";
import { mockUserToken } from "./mock-token";
import { PipelineSource } from "./pipeline";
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
const MAX_SAVED_CHARS = 2 * 1024 * 1024;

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
    const unlimited = cacheSizeBytes === undefined || cacheSizeBytes === CACHE_SIZE_UNLIMITED;
    if (!unlimited && !(cacheSizeBytes >= MIN_CACHE_BYTES)) {
      throw invalidArgument(`cacheSizeBytes must be at least ${MIN_CACHE_BYTES}`);
    }
    if (host === "") throw invalidArgument("the host of the settings is empty");
    if (host !== undefined) this.base = `${ssl ? "https" : "http"}://${host}`;
    if (restBase !== undefined) this.base = restBase;
    if (ignoreUndefinedProperties !== undefined) this.ignoreUndefinedProperties = ignoreUndefinedProperties;
    const kind = isObject(localCache) ? localCache.kind : undefined;
    if (persistence !== undefined) this.persistence = persistence;
    if (kind === "memory" || kind === "persistent") this.persistence = kind === "persistent";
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
    const key = this.storageKey;
    if (key === null) return;
    try {
      await Storage.removeItem(key);
    } catch {
      log("warn", "firestore", "the saved cache could not be removed");
    }
  }

  localCache(): Promise<LocalCache> {
    this.cacheLoad ??= this.loadCache();
    return this.cacheLoad;
  }

  async updateCache(change: (cache: LocalCache) => void): Promise<void> {
    change(await this.localCache());
    this.scheduleSave();
  }

  async cachedDocument(path: string): Promise<CachedDocument | undefined> {
    this.assertRunning();
    const read = (await this.localCache()).read(path, this.overlay());
    if (read === undefined) return undefined;
    return { stored: read.doc ? liveStored({ ...read.doc, pending: read.pending }) : null, pending: read.pending };
  }

  async cachedQuery(target: QueryTarget): Promise<ViewDoc[]> {
    this.assertRunning();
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

  private get storageKey(): string | null {
    if (!this.persistence) return null;
    return `nsh.firebase.firestore.${this.app.name}.${this.restBase}.${this.databaseName}`;
  }

  private async loadCache(): Promise<LocalCache> {
    const cache = new LocalCache(this.databaseName);
    this.cacheState = cache;
    const key = this.storageKey;
    if (key === null) return cache;
    try {
      const text = await Storage.getItem(key);
      if (text) cache.restore(JSON.parse(text));
    } catch {
      log("warn", "firestore", "the saved cache could not be read");
    }
    if (!this.gone) {
      for (const writes of cache.takeSavedWrites()) void this.live.write(writes).catch(() => undefined);
    }
    return cache;
  }

  private scheduleSave(): void {
    if (this.storageKey === null || this.saving !== undefined) return;
    this.saving = setTimeout(() => {
      this.saving = undefined;
      void this.saveCache();
    }, SAVE_DELAY_MS);
  }

  private async saveCache(): Promise<void> {
    const key = this.storageKey;
    const cache = this.cacheState;
    if (key === null || cache === null) return;
    try {
      await Storage.setItem(key, cache.trimmed(MAX_SAVED_CHARS));
    } catch {
      log("warn", "firestore", "the cache could not be saved on this device");
    }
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
  }

  async terminate(): Promise<void> {
    this.gone = true;
    this.liveState?.terminate();
    if (this.saving !== undefined) {
      clearTimeout(this.saving);
      this.saving = undefined;
      await this.saveCache();
    }
    const known = instances.get(this.app);
    if (known?.get(this.databaseId) === this) known.delete(this.databaseId);
  }

  toJSON(): { app: string; databaseId: string } {
    return { app: this.app.name, databaseId: this.databaseId };
  }

  setAuthToken(token: string | null): void {
    this.authToken = token;
  }

  async getDoc(path: string): Promise<DocSnapshot> {
    const response = await this.request("GET", `/${encodePath(splitDocPath(path))}`);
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
    const response = ensureOk(await this.request("POST", ":commit", { writes }));
    try {
      const body: unknown = JSON.parse(response.text);
      return isObject(body) && typeof body.commitTime === "string" ? body.commitTime : null;
    } catch {
      return null;
    }
  }

  async listenHeaders(forceRefresh: boolean): Promise<Record<string, string>> {
    const headers = await this.app.requestHeaders({ auth: this.authToken ? undefined : "Bearer", forceRefresh });
    if (this.authToken) headers.Authorization = `Bearer ${this.authToken}`;
    headers["google-cloud-resource-prefix"] = this.databaseName;
    headers["x-goog-request-params"] = `database=${encodeURIComponent(this.databaseName)}`;
    return headers;
  }

  private async stream(verb: string, parent: string[], body: WireObject): Promise<WireObject[]> {
    const path = parent.length === 0 ? "" : `/${encodePath(parent)}`;
    const response = ensureOk(await this.request("POST", `${path}:${verb}`, body));
    return parseStream(verb, response.status, response.text);
  }

  private async request(method: string, path: string, body?: WireObject): Promise<FirebaseResponse> {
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
