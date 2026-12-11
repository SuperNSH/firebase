import { cleanup, signal } from "nsh";
import { CODES, databaseBaseUrl, FirebaseError, getApp, toFirebaseError, type FirebaseApp } from "../core";
import { type Endpoint, parseEndpoint, restUrl } from "./endpoint";
import { type Done, type EngineListener, statusError, type SyncEngine } from "./engine";
import { DatabaseLink, type OpenSocket, openSocket } from "./link";
import { startListen, type ListenHandle, type ListenStatus, type Listener } from "./listener";
import { joinPath, type Node, parsePath, type Path } from "./node";
import { pushId } from "./push";
import {
  encodeComponent,
  encodeQuery,
  isEmptyQuery,
  ORDER_KEY,
  ORDER_PRIORITY,
  ORDER_VALUE,
  orderOf,
  sortChildren,
  sortedEntries,
  validateQuery,
  type Json,
  type QueryParams,
} from "./query";

export interface TransactionResult {
  committed: boolean;
  snapshot: Json | null;
}

export interface DatabaseConfig {
  url?: string;
  openSocket?: OpenSocket;
}

const MAX_TRANSACTION_ATTEMPTS = 25;

export class Database {
  private endpoint: Endpoint;
  private authToken: string | null = null;
  private connection: DatabaseLink | null = null;

  constructor(
    readonly app: FirebaseApp,
    private readonly config: DatabaseConfig = {},
  ) {
    const { databaseURL, projectId } = app.options;
    const base = config.url ?? databaseBaseUrl(app.options);
    if (!base) {
      throw new FirebaseError(
        CODES.invalidArgument,
        "the app has no databaseURL and no database emulator",
      );
    }
    const own = parseEndpoint(config.url ?? databaseURL ?? `https://${projectId}-default-rtdb.firebaseio.com`);
    const endpoint = parseEndpoint(base);
    this.endpoint = { ...endpoint, namespace: endpoint.namespace ?? own.namespace };
  }

  get baseUrl(): string {
    return this.endpoint.base;
  }

  get link(): DatabaseLink {
    this.app.assertActive();
    return (this.connection ??= new DatabaseLink(
      this.app,
      this.endpoint,
      () => this.authToken,
      this.config.openSocket ?? openSocket,
    ));
  }

  useEmulator(host: string, port: number, token: string | null): void {
    if (this.connection) {
      throw new FirebaseError(CODES.invalidArgument, "connect the database emulator before using the database");
    }
    this.app.connectEmulator("database", { host, port });
    const emulator = parseEndpoint(databaseBaseUrl(this.app.options) ?? "");
    this.endpoint = { ...emulator, namespace: this.endpoint.namespace };
    if (token !== null) this.authToken = token;
  }

  setAuthToken(token: string | null): void {
    this.authToken = token;
    if (token !== null) this.connection?.tokenChanged(token);
    else void this.app.authToken().then((own) => this.connection?.tokenChanged(own)).catch(() => {});
  }

  auth(): string | null {
    return this.authToken;
  }

  async signedIn(): Promise<boolean> {
    return (this.authToken ?? (await this.app.authToken())) !== null;
  }

  ref(path = ""): DatabaseReference {
    return new DatabaseReference(this, joinPath(parsePath(path)).slice(1), {});
  }

  restUrl(path: string, params: [string, string][]): string {
    return restUrl(this.endpoint, parsePath(path).map(encodeComponent).join("/"), params);
  }

  operation(run: (engine: SyncEngine, done: Done) => void): Promise<void> {
    return new Promise((resolve, reject) => {
      this.link.act((engine) => run(engine, (error) => (error ? reject(error) : resolve())));
    });
  }
}

const databases = new Map<FirebaseApp, Map<string, Database>>();

export function getDatabase(app: FirebaseApp = getApp(), url?: string): Database {
  let known = databases.get(app);
  if (!known) {
    known = new Map();
    databases.set(app, known);
    app.onDelete(() => {
      databases.delete(app);
    });
  }
  let db = known.get(url ?? "");
  if (!db) {
    db = new Database(app, { url });
    known.set(url ?? "", db);
  }
  return db;
}

interface DatabaseResponse {
  status: number;
  ok: boolean;
  text: string;
  header(name: string): string | null;
}

async function request(app: FirebaseApp, url: string, init: RequestInit = {}): Promise<DatabaseResponse> {
  try {
    const appCheck = await app.appCheckToken().catch(() => null);
    const headers = { ...(init.headers as Record<string, string> | undefined) };
    if (appCheck) headers["X-Firebase-AppCheck"] = appCheck;
    const response = await fetch(url, { ...init, headers });
    const text = await response.text();
    return {
      status: response.status,
      ok: response.ok,
      text,
      header: (name) => response.headers.get(name),
    };
  } catch (error) {
    throw toFirebaseError(error);
  }
}

function mapStatus(response: DatabaseResponse): DatabaseResponse {
  const status = response.status;
  if (status >= 200 && status < 300) return response;
  let message = response.text;
  try {
    const body = JSON.parse(message) as Record<string, unknown>;
    if (body && typeof body.error === "string") message = body.error;
  } catch {}
  const code =
    status === 401 || status === 403
      ? CODES.accessDenied
      : status === 400 || status === 404
        ? CODES.invalidArgument
        : CODES.network;
  throw new FirebaseError(code, `${message} (${status})`);
}

function parseOptional(text: string): Json | null {
  if (text === "" || text === "null") return null;
  try {
    return JSON.parse(text) as Json;
  } catch {
    throw new FirebaseError(CODES.network, "the database sent invalid JSON");
  }
}

function jsonInOrder(query: QueryParams, node: Node): Json {
  const json = node.toJson();
  if (isEmptyQuery(query) || json === null || typeof json !== "object" || Array.isArray(json)) return json;
  return Object.fromEntries(sortedEntries(query, node).map(([key, child]) => [key, child.toJson()]));
}

export class DatabaseReference {
  constructor(
    readonly db: Database,
    readonly path: string,
    readonly query: QueryParams,
  ) {}

  get segments(): Path {
    return parsePath(this.path);
  }

  get key(): string | null {
    return this.segments[this.segments.length - 1] ?? null;
  }

  get ref(): DatabaseReference {
    return new DatabaseReference(this.db, this.path, {});
  }

  get root(): DatabaseReference {
    return new DatabaseReference(this.db, "", {});
  }

  get parent(): DatabaseReference | null {
    const segments = this.segments;
    return segments.length === 0 ? null : new DatabaseReference(this.db, segments.slice(0, -1).join("/"), {});
  }

  isEqual(other: DatabaseReference | null): boolean {
    const id = (reference: DatabaseReference) => JSON.stringify(encodeQuery(reference.query));
    return other !== null && this.db === other.db && this.path === other.path && id(this) === id(other);
  }

  toString(): string {
    return `${this.db.baseUrl}/${this.segments.map(encodeComponent).join("/")}`;
  }

  toJSON(): string {
    return this.toString();
  }

  child(path: string): DatabaseReference {
    return new DatabaseReference(this.db, [...this.segments, ...parsePath(path)].join("/"), {});
  }

  async get(): Promise<Json | null> {
    validateQuery(this.query);
    if (await this.db.signedIn()) {
      return jsonInOrder(this.query, await this.db.link.get(this.segments, this.query));
    }
    const value = parseOptional(mapStatus(await this.request(encodeQuery(this.query))).text);
    return value !== null && !isEmptyQuery(this.query) ? sortChildren(value, orderOf(this.query)) : value;
  }

  async set(value: Json): Promise<void> {
    if (await this.db.signedIn()) {
      return this.db.operation((engine, done) => engine.set(this.segments, value, done));
    }
    mapStatus(await this.request([], { method: "PUT", body: JSON.stringify(value) }));
  }

  async update(value: Record<string, Json>): Promise<void> {
    if (await this.db.signedIn()) {
      return this.db.operation((engine, done) => engine.update(this.segments, value, done));
    }
    mapStatus(await this.request([], { method: "PATCH", body: JSON.stringify(value) }));
  }

  async remove(): Promise<void> {
    if (await this.db.signedIn()) return this.set(null);
    mapStatus(await this.request([], { method: "DELETE" }));
  }

  async push(value: Json): Promise<string> {
    const id = pushId(Date.now());
    await this.child(id).set(value);
    return id;
  }

  async transaction(
    apply: (current: Json | null) => Json | undefined,
  ): Promise<TransactionResult> {
    if (await this.db.signedIn()) return this.transactionLive(apply);
    for (let round = 0; round < MAX_TRANSACTION_ATTEMPTS; round++) {
      const read = mapStatus(await this.request([], { headers: { "X-Firebase-ETag": "true" } }));
      const etag = read.header("etag");
      if (!etag) {
        throw new FirebaseError(CODES.network, "the database sent no ETag for the transaction read");
      }
      const current = parseOptional(read.text);
      const next = apply(current);
      if (next === undefined) {
        return { committed: false, snapshot: current };
      }
      const write = await this.request([], {
        method: "PUT",
        headers: { "if-match": etag },
        body: JSON.stringify(next),
      });
      if (write.status >= 200 && write.status < 300) {
        return { committed: true, snapshot: parseOptional(write.text) };
      }
      if (write.status === 412) {
        continue;
      }
      mapStatus(write);
    }
    throw statusError("maxretry");
  }

  orderByChild(key: string): DatabaseReference {
    return this.withQuery({ orderBy: key });
  }

  orderByKey(): DatabaseReference {
    return this.orderByChild(ORDER_KEY);
  }

  orderByValue(): DatabaseReference {
    return this.orderByChild(ORDER_VALUE);
  }

  orderByPriority(): DatabaseReference {
    return this.orderByChild(ORDER_PRIORITY);
  }

  startAt(value: Json, key?: string): DatabaseReference {
    return this.withQuery({ startAt: value, startKey: key });
  }

  startAfter(value: Json, key?: string): DatabaseReference {
    return this.withQuery({ startAfter: value, startKey: key });
  }

  endAt(value: Json, key?: string): DatabaseReference {
    return this.withQuery({ endAt: value, endKey: key });
  }

  endBefore(value: Json, key?: string): DatabaseReference {
    return this.withQuery({ endBefore: value, endKey: key });
  }

  equalTo(value: Json, key?: string): DatabaseReference {
    return this.withQuery({ equalTo: value, startKey: key, endKey: key });
  }

  limitToFirst(count: number): DatabaseReference {
    return this.withQuery({ limitToFirst: count });
  }

  limitToLast(count: number): DatabaseReference {
    return this.withQuery({ limitToLast: count });
  }

  listen(listener: Listener): ListenHandle {
    validateQuery(this.query);
    let stop: (() => void) | null = null;
    let signedIn = false;
    let over = false;
    const begin = (live: boolean) => {
      if (over || (signedIn && stop)) return;
      stop?.();
      signedIn = live;
      stop = live ? this.listenLive(listener) : startListen({ url: () => this.streamUrl(), listener }).off;
    };
    const stopWatching = this.db.app.onAuthTokenChanged((token) => {
      if (token !== null) begin(true);
    });
    void this.db.signedIn().then(begin, () => begin(false));
    return {
      off(): void {
        over = true;
        stopWatching();
        stop?.();
      },
    };
  }

  onValue(): { data: () => Json | null; status: () => ListenStatus; off(): void } {
    const data = signal<Json | null>(null);
    const status = signal<ListenStatus>("connecting");
    const handle = this.listen((value, state) => {
      data.set(value);
      status.set(state);
    });
    cleanup(() => handle.off());
    return {
      data: () => data(),
      status: () => status(),
      off: () => handle.off(),
    };
  }

  private withQuery(change: Partial<QueryParams>): DatabaseReference {
    return new DatabaseReference(this.db, this.path, { ...this.query, ...change });
  }

  private request(params: [string, string][], init?: RequestInit): Promise<DatabaseResponse> {
    return request(this.db.app, this.db.restUrl(this.path, params), init);
  }

  private streamUrl(): string {
    return this.db.restUrl(this.path, encodeQuery(this.query));
  }

  private transactionLive(apply: (current: Json | null) => Json | undefined): Promise<TransactionResult> {
    return new Promise((resolve, reject) => {
      this.db.link.act((engine) =>
        engine.transaction(this.segments, apply, true, (error, committed, node) => {
          if (error) reject(error);
          else resolve({ committed, snapshot: node.toJson() });
        }),
      );
    });
  }

  private listenLive(listener: Listener): () => void {
    let value: Json | null = null;
    let status: ListenStatus = "connecting";
    const report = (change: { value?: Json | null; status?: ListenStatus }) => {
      value = change.value === undefined ? value : change.value;
      status = change.status ?? status;
      listener(value, status);
    };
    const connection: EngineListener = {
      type: "value",
      event: ({ node }) => {
        if (node.leaf === true) report({ status: "live" });
        else if (status === "live") report({ status: "reconnecting" });
      },
      cancel: () => {},
    };
    const data: EngineListener = {
      type: "value",
      event: ({ node }) => report({ value: jsonInOrder(this.query, node) }),
      cancel: () => {
        stop();
        report({ status: "revoked" });
      },
    };
    const stop = () =>
      this.db.link.act((engine) => {
        engine.removeListener(CONNECTED, {}, connection);
        engine.removeListener(this.segments, this.query, data);
      });
    report({});
    this.db.link.act((engine) => {
      engine.addListener(CONNECTED, {}, connection);
      engine.addListener(this.segments, this.query, data);
    });
    return stop;
  }
}

const CONNECTED: Path = [".info", "connected"];

export function ref(db: Database, path?: string): DatabaseReference {
  return db.ref(path);
}
