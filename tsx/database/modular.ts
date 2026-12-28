import { platform } from "nsh";
import { CODES, FirebaseError, onLog, setLogLevel } from "../core";
import { Database, DatabaseReference } from "./database";
import type { Done, EngineListener, EventType, SyncEngine } from "./engine";
import { forceTransport } from "./long-poll";
import { joinPath, type Path } from "./node";
import { pushId } from "./push";
import { type Json, type QueryParams, queryId, validateQuery } from "./query";
import { DataSnapshot, type Priority } from "./snapshot";
import { invalidArgument, readable, validPriority, validUpdate, validValue, writable } from "./validate";

export type Query = DatabaseReference;
export type Unsubscribe = () => void;
export type SnapshotCallback = (snapshot: DataSnapshot, previousChildName: string | null) => unknown;
export type CancelCallback = (error: FirebaseError) => unknown;

export interface ListenerOptions {
  onlyOnce?: boolean;
}

export interface TransactionOptions {
  applyLocally?: boolean;
}

export interface TransactionOutcome {
  committed: boolean;
  snapshot: DataSnapshot;
}

export type QueryConstraintType =
  | "endAt"
  | "endBefore"
  | "equalTo"
  | "limitToFirst"
  | "limitToLast"
  | "orderByChild"
  | "orderByKey"
  | "orderByPriority"
  | "orderByValue"
  | "startAfter"
  | "startAt";

export interface QueryConstraint {
  readonly type: QueryConstraintType;
  apply(query: Query): Query;
}

export interface ThenableReference extends DatabaseReference, Pick<Promise<DatabaseReference>, "then" | "catch"> {}

export interface EmulatorMockTokenOptions {
  user_id?: string;
  sub?: string;
  [claim: string]: unknown;
}

type Bound = number | string | boolean | null;

const MIN_CACHE_BYTES = 1_048_576;
const MAX_CACHE_BYTES = 2 * 1024 * 1024;

function operation(
  ref: DatabaseReference,
  prepare: (path: Path) => (engine: SyncEngine, done: Done) => void,
): Promise<void> {
  return Promise.resolve().then(() => ref.db.operation(prepare(writable(ref.segments))));
}

export function set(ref: DatabaseReference, value: unknown): Promise<void> {
  return operation(ref, (path) => {
    const json = validValue(value);
    return (engine, done) => engine.set(path, json, done);
  });
}

export function setWithPriority(ref: DatabaseReference, value: unknown, priority: Priority): Promise<void> {
  return operation(ref, (path) => {
    const [json, own] = [validValue(value), validPriority(priority)];
    return (engine, done) => engine.set(path, json, done, own);
  });
}

export function setPriority(ref: DatabaseReference, priority: Priority): Promise<void> {
  return operation(ref, (path) => {
    const own = validPriority(priority);
    return (engine, done) => engine.set([...path, ".priority"], own, done);
  });
}

export function update(ref: DatabaseReference, values: object): Promise<void> {
  return operation(ref, (path) => {
    const changes = validUpdate(values);
    return (engine, done) => engine.update(path, changes, done);
  });
}

export function remove(ref: DatabaseReference): Promise<void> {
  return set(ref, null);
}

export function push(parent: DatabaseReference, value?: unknown): ThenableReference {
  const key = pushId(Date.now() + parent.db.link.serverTimeOffset);
  const plain = parent.ref.child(key);
  const written = value === undefined ? Promise.resolve() : set(plain, value);
  const pushed = written.then(() => plain);
  pushed.catch(() => {});
  return Object.assign(parent.ref.child(key), {
    then: pushed.then.bind(pushed),
    catch: pushed.catch.bind(pushed),
  }) as ThenableReference;
}

export function child(parent: DatabaseReference, path: string): DatabaseReference {
  return parent.child(path);
}

export function refFromURL(db: Database, url: string): DatabaseReference {
  const [address] = url.split("?");
  const base = db.baseUrl;
  if (address !== base && !address.startsWith(`${base}/`)) {
    throw invalidArgument("refFromURL takes a URL of this database");
  }
  return db.ref(decodeURIComponent(address.slice(base.length)));
}

export async function get(query: Query): Promise<DataSnapshot> {
  validateQuery(query.query);
  return new DataSnapshot(query.ref, await query.db.link.get(readable(query.segments), query.query), query.query);
}

function constraint(type: QueryConstraintType, apply: (query: Query) => Query): QueryConstraint {
  return { type, apply };
}

export function query(source: Query, ...constraints: QueryConstraint[]): Query {
  return constraints.reduce((current, { apply }) => {
    const next = apply(current);
    validateQuery(next.query);
    return next;
  }, source);
}

export function endAt(value: Bound, key?: string): QueryConstraint {
  return constraint("endAt", (query) => query.endAt(value, key));
}

export function endBefore(value: Bound, key?: string): QueryConstraint {
  return constraint("endBefore", (query) => query.endBefore(value, key));
}

export function startAt(value: Bound = null, key?: string): QueryConstraint {
  return constraint("startAt", (query) => query.startAt(value, key));
}

export function startAfter(value: Bound, key?: string): QueryConstraint {
  return constraint("startAfter", (query) => query.startAfter(value, key));
}

export function equalTo(value: Bound, key?: string): QueryConstraint {
  return constraint("equalTo", (query) => query.equalTo(value, key));
}

export function limitToFirst(limit: number): QueryConstraint {
  return constraint("limitToFirst", (query) => query.limitToFirst(limit));
}

export function limitToLast(limit: number): QueryConstraint {
  return constraint("limitToLast", (query) => query.limitToLast(limit));
}

function ordering(type: QueryConstraintType, apply: (query: Query) => Query): QueryConstraint {
  return constraint(type, (query) => {
    if (query.query.orderBy !== undefined) throw invalidArgument("a query has one orderBy");
    return apply(query);
  });
}

export function orderByChild(path: string): QueryConstraint {
  return ordering("orderByChild", (query) => query.orderByChild(path));
}

export function orderByKey(): QueryConstraint {
  return ordering("orderByKey", (query) => query.orderByKey());
}

export function orderByPriority(): QueryConstraint {
  return ordering("orderByPriority", (query) => query.orderByPriority());
}

export function orderByValue(): QueryConstraint {
  return ordering("orderByValue", (query) => query.orderByValue());
}

interface Registration {
  path: string;
  id: string;
  type: EventType;
  callback: SnapshotCallback;
  stop(): void;
}

const registrations = new WeakMap<Database, Set<Registration>>();

function registrationsOf(db: Database): Set<Registration> {
  let known = registrations.get(db);
  if (!known) {
    known = new Set();
    registrations.set(db, known);
  }
  return known;
}

type CancelOrOptions = CancelCallback | ListenerOptions;

function listen(
  type: EventType,
  query: Query,
  callback: SnapshotCallback,
  cancelOrOptions?: CancelOrOptions,
  trailing?: ListenerOptions,
): Unsubscribe {
  const cancel = typeof cancelOrOptions === "function" ? cancelOrOptions : undefined;
  const { onlyOnce = false } = (typeof cancelOrOptions === "object" ? cancelOrOptions : trailing) ?? {};
  validateQuery(query.query);
  const path = readable(query.segments);
  const known = registrationsOf(query.db);
  const listener: EngineListener = {
    type,
    event: ({ key, node, previous }) => {
      if (onlyOnce) stop();
      const snapshot =
        key === null ? new DataSnapshot(query.ref, node, query.query) : new DataSnapshot(query.ref.child(key), node);
      callback(snapshot, previous);
    },
    cancel: (error) => {
      known.delete(registration);
      cancel?.(error);
    },
  };
  const stop = () => {
    if (known.delete(registration)) query.db.link.act((engine) => engine.removeListener(path, query.query, listener));
  };
  const registration: Registration = { path: joinPath(path), id: queryId(query.query), type, callback, stop };
  known.add(registration);
  query.db.link.act((engine) => engine.addListener(path, query.query, listener));
  return stop;
}

export function onValue(
  query: Query,
  callback: (snapshot: DataSnapshot) => unknown,
  cancelOrOptions?: CancelOrOptions,
  options?: ListenerOptions,
): Unsubscribe {
  return listen("value", query, callback, cancelOrOptions, options);
}

export function onChildAdded(
  query: Query,
  callback: SnapshotCallback,
  cancelOrOptions?: CancelOrOptions,
  options?: ListenerOptions,
): Unsubscribe {
  return listen("child_added", query, callback, cancelOrOptions, options);
}

export function onChildChanged(
  query: Query,
  callback: SnapshotCallback,
  cancelOrOptions?: CancelOrOptions,
  options?: ListenerOptions,
): Unsubscribe {
  return listen("child_changed", query, callback, cancelOrOptions, options);
}

export function onChildMoved(
  query: Query,
  callback: SnapshotCallback,
  cancelOrOptions?: CancelOrOptions,
  options?: ListenerOptions,
): Unsubscribe {
  return listen("child_moved", query, callback, cancelOrOptions, options);
}

export function onChildRemoved(
  query: Query,
  callback: (snapshot: DataSnapshot) => unknown,
  cancelOrOptions?: CancelOrOptions,
  options?: ListenerOptions,
): Unsubscribe {
  return listen("child_removed", query, callback, cancelOrOptions, options);
}

export function off(query: Query, eventType?: EventType, callback?: SnapshotCallback): void {
  const [path, id] = [joinPath(query.segments), queryId(query.query)];
  for (const registration of [...registrationsOf(query.db)]) {
    const matches =
      registration.path === path &&
      registration.id === id &&
      (eventType === undefined || registration.type === eventType) &&
      (callback === undefined || registration.callback === callback);
    if (matches) registration.stop();
  }
}

export class OnDisconnect {
  constructor(private readonly ref: DatabaseReference) {}

  set(value: unknown): Promise<void> {
    return this.setWithPriority(value, null);
  }

  setWithPriority(value: unknown, priority: Priority): Promise<void> {
    return operation(this.ref, (path) => {
      const [json, own] = [validValue(value), validPriority(priority)];
      return (engine, done) => engine.onDisconnect("o", path, json, done, own);
    });
  }

  update(values: object): Promise<void> {
    return operation(this.ref, (path) => {
      const changes = validUpdate(values);
      return (engine, done) => engine.onDisconnect("om", path, changes, done);
    });
  }

  remove(): Promise<void> {
    return this.set(null);
  }

  cancel(): Promise<void> {
    return operation(this.ref, (path) => (engine, done) => engine.onDisconnect("oc", path, null, done));
  }
}

export function onDisconnect(ref: DatabaseReference): OnDisconnect {
  return new OnDisconnect(ref);
}

export function runTransaction(
  ref: DatabaseReference,
  transactionUpdate: (current: any) => unknown,
  options: TransactionOptions = {},
): Promise<TransactionOutcome> {
  return new Promise((resolve, reject) => {
    const path = writable(ref.segments);
    const apply = (current: Json): Json | undefined => {
      const next = transactionUpdate(current);
      return next === undefined ? undefined : validValue(next);
    };
    ref.db.link.act((engine) =>
      engine.transaction(path, apply, options.applyLocally ?? true, (error, committed, node) => {
        if (error) reject(error);
        else resolve({ committed, snapshot: new DataSnapshot(ref.ref, node) });
      }),
    );
  });
}

const kept = new WeakMap<Database, Map<string, EngineListener>>();

export async function keepSynced(query: Query, keep: boolean): Promise<void> {
  const path = readable(query.segments);
  const { db, query: params } = query;
  const held = kept.get(db) ?? new Map<string, EngineListener>();
  kept.set(db, held);
  const key = `${joinPath(path)}|${queryId(params)}`;
  const listener = held.get(key);
  if (keep && !listener) {
    const idle: EngineListener = { type: "value", event: () => {}, cancel: () => held.delete(key) };
    held.set(key, idle);
    db.link.act((engine) => engine.addListener(path, params, idle));
  }
  if (!keep && listener) {
    held.delete(key);
    db.link.act((engine) => engine.removeListener(path, params, listener));
  }
}

export function goOffline(db: Database): void {
  db.link.goOffline();
}

export function goOnline(db: Database): void {
  db.link.goOnline();
}

export async function purgeOutstandingWrites(db: Database): Promise<void> {
  db.link.act((engine) => engine.cancelWrites());
}

export function getServerTime(db: Database): Date {
  db.link.act((engine) => engine.connect());
  return new Date(Date.now() + db.link.serverTimeOffset);
}

export function serverTimestamp(): object {
  return { ".sv": "timestamp" };
}

export function increment(delta: number): object {
  if (!Number.isFinite(delta)) throw invalidArgument("increment takes a finite number");
  return { ".sv": { increment: delta } };
}

export async function setPersistenceEnabled(db: Database, enabled: boolean): Promise<void> {
  await db.link.persist(enabled);
}

export async function setPersistenceCacheSizeBytes(db: Database, bytes: number): Promise<void> {
  if (!(bytes >= MIN_CACHE_BYTES && bytes <= MAX_CACHE_BYTES)) {
    throw invalidArgument("the cache size is from 1 MB to 2 MB: NSH Storage holds 5 MiB for the whole app");
  }
  db.link.limitSaved(bytes);
}

export async function setLoggingEnabled(_db: Database, enabled: boolean): Promise<void> {
  enableLogging(enabled);
}

export function enableLogging(enabledOrLogger: boolean | ((message: string) => unknown)): void {
  if (typeof enabledOrLogger === "function") {
    onLog(({ type, message }) => {
      if (type === "database") enabledOrLogger(message);
    });
    return;
  }
  setLogLevel(enabledOrLogger ? "debug" : "warn");
}

export function forceWebSockets(): void {
  forceTransport(false);
}

export function forceLongPolling(): void {
  if (platform.os === "web") {
    // why: the official SDK long polls in browsers with script tags, not fetch.
    throw new FirebaseError(CODES.unavailable, "long polling needs a native app");
  }
  forceTransport(true);
}

function mockToken(user: EmulatorMockTokenOptions, projectId: string): string {
  const sub = user.sub ?? user.user_id;
  if (!sub) throw invalidArgument("mockUserToken needs sub or user_id");
  const encode = (part: object) =>
    btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(part)))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const iat = typeof user.iat === "number" ? user.iat : 0;
  const claims = {
    iss: `https://securetoken.google.com/${projectId}`,
    aud: projectId,
    iat,
    exp: iat + 3600,
    auth_time: iat,
    sub,
    user_id: sub,
    firebase: { sign_in_provider: "custom", identities: {} },
    ...user,
  };
  return `${encode({ alg: "none", type: "JWT" })}.${encode(claims)}.`;
}

export function connectDatabaseEmulator(
  db: Database,
  host: string,
  port: number,
  options: { mockUserToken?: EmulatorMockTokenOptions | string } = {},
): void {
  const { mockUserToken } = options;
  const token =
    typeof mockUserToken === "object" ? mockToken(mockUserToken, db.app.options.projectId) : (mockUserToken ?? null);
  db.useEmulator(host, port, token);
}
