import { FirebaseError } from "../core/error";
import { WIRE_CODES } from "../core/wire.gen";
import { EMPTY, joinPath, Node, nodeFromJson, overlaps, parsePath, type Path, startsWith } from "./node";
import {
  type Entry,
  isEmptyQuery,
  type Json,
  loadsEverything,
  movesBetween,
  queryId,
  type QueryParams,
  select,
  sortedEntries,
  wireId,
  wireQuery,
} from "./query";

const CODES = { ...WIRE_CODES.database, writeCancelled: "database/write-cancelled" };
const MAX_TRANSACTION_ATTEMPTS = 25;
const MAX_FRAME_COUNT_LENGTH = 6;

type JsonObject = { [key: string]: Json };

export type EventType = "value" | "child_added" | "child_changed" | "child_moved" | "child_removed";

export interface EngineEvent {
  type: EventType;
  key: string | null;
  node: Node;
  previous: string | null;
}

export interface EngineListener {
  type: EventType;
  event(event: EngineEvent): void;
  cancel(error: FirebaseError): void;
}

export type Done = (error: FirebaseError | null) => void;
export type GetDone = (error: FirebaseError | null, node: Node) => void;
export type TransactionDone = (error: FirebaseError | null, committed: boolean, node: Node) => void;

export type Output =
  | { kind: "send"; message: string }
  | { kind: "connect" }
  | { kind: "appCheck" }
  | { kind: "drop"; refreshToken: boolean; stop: boolean }
  | { kind: "host"; host: string }
  | { kind: "warn"; text: string }
  | { kind: "run"; run: () => void };

export interface SavedWrite {
  action: "p" | "m";
  path: string;
  data: Json;
}

export interface SavedNode {
  path: string;
  id: string;
  data: Json;
}

interface View {
  node: Node;
  complete: boolean;
}

interface Target {
  path: Path;
  query: QueryParams;
  id: string;
  server: Node | null;
  view: View;
  listeners: Set<EngineListener>;
}

interface Listen {
  path: Path;
  query: QueryParams;
  tag: number | null;
}

interface Write {
  id: number;
  path: Path;
  node: Node;
  visible: boolean;
}

interface Put {
  action: "p" | "m";
  path: string;
  data: Json;
  hash: string | null;
  writeId: number;
  sent: boolean;
  done(status: string): void;
}

interface Get {
  path: Path;
  query: QueryParams;
  done: GetDone;
}

interface Transaction {
  path: Path;
  update: (current: Json) => Json | undefined;
  done: TransactionDone;
  applyLocally: boolean;
  status: "computing" | "ready" | "sent";
  overridden: boolean;
  attempts: number;
  writeId: number;
  input: Node;
  output: Node;
  data: Json;
  listener: EngineListener;
}

interface DisconnectPut {
  action: "o" | "om" | "oc";
  path: string;
  data: Json;
  done(status: string): void;
}

interface DisconnectWrite {
  path: Path;
  node: Node;
}

const NOTHING: View = { node: EMPTY, complete: false };
const INFO = ".info";

const targetKey = (path: Path, id: string) => `${joinPath(path)}|${id}`;

export function statusError(status: string): FirebaseError {
  switch (status) {
    case "permission_denied":
      return new FirebaseError(CODES.permissionDenied, "the database rules refused this", status);
    case "unavailable":
      return new FirebaseError(CODES.unavailable, "the database is unavailable", status);
    case "datastale":
      return new FirebaseError(CODES.dataStale, "the data changed before the write", status);
    case "disconnect":
      return new FirebaseError(CODES.disconnected, "the connection was lost before the write was confirmed");
    case "maxretry":
      return new FirebaseError(CODES.maxRetries, "the transaction kept losing to other writes");
    case "set":
      return new FirebaseError(CODES.overriddenBySet, "a later write replaced the transaction");
    case "write_cancelled":
      return new FirebaseError(CODES.writeCancelled, "the app cancelled its waiting writes");
    default:
      return new FirebaseError(CODES.operationFailed, "the database refused the operation", status);
  }
}

function isObject(json: unknown): json is JsonObject {
  return typeof json === "object" && json !== null && !Array.isArray(json);
}

function entriesOf(json: Json): [string, Json][] {
  return json !== null && typeof json === "object" ? Object.entries(json) : [];
}

export class SyncEngine {
  connected = false;
  remembers = false;
  serverTimeOffset = 0;
  private outputs: Output[] = [];
  private readonly targets = new Map<string, Target>();
  private readonly listens = new Map<string, Listen>();
  private readonly saved = new Map<string, Node>();
  private info = nodeFromJson({ connected: false, serverTimeOffset: 0 });
  private writes: Write[] = [];
  private puts: Put[] = [];
  private gets: Get[] = [];
  private disconnectPuts: DisconnectPut[] = [];
  private disconnectWrites: DisconnectWrite[] = [];
  private transactions: Transaction[] = [];
  private readonly replies = new Map<number, (body: JsonObject) => void>();
  private auth: string | null = null;
  private appCheck: string | null = null;
  private requests = 0;
  private lastId = 0;
  private frames = { waiting: 0, text: "" };

  constructor(private readonly now: () => number) {}

  take(): Output[] {
    const outputs = this.outputs;
    this.outputs = [];
    return outputs;
  }

  connect(): void {
    if (!this.connected) this.outputs.push({ kind: "connect" });
  }

  setCredentials(auth: string | null, appCheck: string | null): void {
    this.auth = auth;
    this.appCheck = appCheck;
  }

  changeAuth(token: string | null): void {
    if (token === this.auth) return;
    this.auth = token;
    if (!this.connected) return;
    if (token === null) this.request("unauth", {});
    else this.sendAuth();
  }

  changeAppCheck(token: string): void {
    this.appCheck = token;
    if (this.connected) this.sendAppCheck();
  }

  receive(text: string): void {
    if (this.frames.waiting === 0 && text.length <= MAX_FRAME_COUNT_LENGTH && /^\d+$/.test(text)) {
      this.frames = { waiting: Number(text), text: "" };
      return;
    }
    this.frames.text += text;
    this.frames.waiting -= 1;
    if (this.frames.waiting > 0) return;
    const whole = this.frames.text;
    this.frames = { waiting: 0, text: "" };
    let message: unknown;
    try {
      message = JSON.parse(whole);
    } catch {
      this.drop(false);
      return;
    }
    if (!isObject(message) || !isObject(message.d)) return;
    if (message.t === "c") this.control(message.d);
    if (message.t === "d") this.data(message.d);
  }

  lost(): void {
    const wasConnected = this.connected;
    this.connected = false;
    this.frames = { waiting: 0, text: "" };
    this.replies.clear();
    const unsure = this.puts.filter((put) => put.sent && put.hash !== null);
    this.puts = this.puts.filter((put) => !unsure.includes(put));
    for (const put of this.puts) put.sent = false;
    for (const put of unsure) put.done("disconnect");
    if (!wasConnected) return;
    this.setInfo("connected", false);
    const fired = this.disconnectWrites;
    this.disconnectWrites = [];
    for (const { path, node } of fired) {
      this.overrideTransactions(path);
      this.applyServer(path, node.resolve(this.local(path), this.serverTime()), null);
      this.refresh([path]);
    }
  }

  fail(error: FirebaseError): void {
    const gets = this.gets;
    const disconnects = this.disconnectPuts;
    this.gets = [];
    this.disconnectPuts = [];
    for (const get of gets) this.run(() => get.done(error, EMPTY));
    for (const put of disconnects) put.done("unavailable");
    this.cancelWrites("unavailable");
    for (const [key, target] of this.targets) {
      if (!this.isInfo(target.path)) this.cancelTarget(key, target, error);
    }
    this.listens.clear();
  }

  addListener(path: Path, query: QueryParams, listener: EngineListener): void {
    const id = queryId(query);
    const key = targetKey(path, id);
    let target = this.targets.get(key);
    if (!target) {
      target = { path, query, id, server: this.seed(path, key), view: NOTHING, listeners: new Set() };
      target.view = this.viewOf(target);
      this.targets.set(key, target);
      this.syncListens();
    }
    if (this.isInfo(path)) this.connect();
    target.listeners.add(listener);
    const { node, complete } = target.view;
    if (listener.type === "child_added") {
      let previous: string | null = null;
      for (const [child, value] of sortedEntries(query, node)) {
        this.emit(target, listener, { type: "child_added", key: child, node: value, previous });
        previous = child;
      }
    }
    if (listener.type === "value" && complete) {
      this.emit(target, listener, { type: "value", key: null, node, previous: null });
    }
  }

  removeListener(path: Path, query: QueryParams, listener: EngineListener): void {
    const key = targetKey(path, queryId(query));
    const target = this.targets.get(key);
    if (!target?.listeners.delete(listener) || target.listeners.size > 0) return;
    this.forget(key, target);
    this.syncListens();
  }

  get(path: Path, query: QueryParams, done: GetDone): () => void {
    const server = this.completeAt(path, query);
    if (server) {
      const view = this.overlay(path, server, query);
      this.run(() => done(null, view.node));
      return () => {};
    }
    const get: Get = { path, query, done };
    this.gets.push(get);
    if (this.connected) this.sendGet(get);
    this.connect();
    return () => {
      this.gets = this.gets.filter((other) => other !== get);
    };
  }

  cached(path: Path, query: QueryParams): Node | null {
    const saved = this.saved.get(targetKey(path, queryId(query))) ?? this.savedAbove(path);
    return saved ? this.overlay(path, saved, query).node : null;
  }

  set(path: Path, json: Json, done: Done, priority: Json = null): void {
    const raw = nodeFromJson(json, priority);
    this.write("p", path, raw.toJson(true), [[path, raw]], done);
  }

  update(path: Path, values: JsonObject, done: Done): void {
    const changes = Object.entries(values).map(([key, value]): [Path, Node] => [
      [...path, ...parsePath(key)],
      nodeFromJson(value),
    ]);
    const data: JsonObject = {};
    for (const [key, value] of Object.entries(values)) data[key] = nodeFromJson(value).toJson(true);
    this.write("m", path, data, changes, done);
  }

  onDisconnect(action: "o" | "om" | "oc", path: Path, json: Json, done: Done, priority: Json = null): void {
    const raw = nodeFromJson(json, priority);
    const changes: [Path, Node][] =
      action === "om"
        ? entriesOf(json).map(([key, value]) => [[...path, ...parsePath(key)], nodeFromJson(value)])
        : [[path, raw]];
    const entry: DisconnectPut = {
      action,
      path: joinPath(path),
      data: action === "o" ? raw.toJson(true) : json,
      done: (status: string) => {
        if (status === "ok") {
          this.disconnectWrites = this.disconnectWrites.filter((write) =>
            changes.every(([changed]) => !startsWith(write.path, changed)),
          );
          if (action !== "oc") this.disconnectWrites.push(...changes.map(([at, node]) => ({ path: at, node })));
        }
        this.finish(done, status);
      },
    };
    if (this.connected) this.sendDisconnect(entry);
    else {
      this.disconnectPuts.push(entry);
      this.connect();
    }
  }

  transaction(
    path: Path,
    update: (current: Json) => Json | undefined,
    applyLocally: boolean,
    done: TransactionDone,
  ): void {
    const listener: EngineListener = { type: "value", event: () => {}, cancel: () => {} };
    const transaction: Transaction = {
      path,
      update,
      done,
      applyLocally,
      status: "computing",
      overridden: false,
      attempts: 0,
      writeId: 0,
      input: EMPTY,
      output: EMPTY,
      data: null,
      listener,
    };
    this.addListener(path, {}, listener);
    this.transactions.push(transaction);
    this.compute(transaction);
  }

  cancelWrites(status = "write_cancelled"): void {
    const puts = this.puts;
    this.puts = [];
    for (const put of puts) put.done(status);
    for (const transaction of [...this.transactions]) this.endTransaction(transaction, statusError(status), false, EMPTY);
  }

  restore(nodes: SavedNode[], writes: SavedWrite[]): void {
    for (const { path, id, data } of nodes) this.saved.set(targetKey(parsePath(path), id), nodeFromJson(data));
    for (const [key, target] of this.targets) target.server ??= this.seed(target.path, key);
    for (const { action, path, data } of writes) {
      const at = parsePath(path);
      const changes: [Path, Node][] =
        action === "p"
          ? [[at, nodeFromJson(data)]]
          : entriesOf(data).map(([key, value]) => [[...at, ...parsePath(key)], nodeFromJson(value)]);
      this.write(action, at, data, changes, () => {});
    }
    this.refresh([[]]);
  }

  forgetSaved(): void {
    this.saved.clear();
  }

  save(): { nodes: SavedNode[]; writes: SavedWrite[] } {
    for (const [key, target] of this.targets) this.keep(key, target);
    const nodes = [...this.saved].map(([key, node]) => {
      const split = key.indexOf("|");
      return { path: key.slice(0, split), id: key.slice(split + 1), data: node.toJson(true) };
    });
    const writes = this.puts
      .filter((put) => put.hash === null)
      .map(({ action, path, data }) => ({ action, path, data }));
    return { nodes, writes };
  }

  private run(run: () => void): void {
    this.outputs.push({ kind: "run", run });
  }

  private drop(refreshToken: boolean, stop = false): void {
    this.outputs.push({ kind: "drop", refreshToken, stop });
  }

  private finish(done: Done, status: string): void {
    const error = status === "ok" ? null : statusError(status);
    this.run(() => done(error));
  }

  private serverTime(): number {
    return this.now() + this.serverTimeOffset;
  }

  private request(action: string, body: Json, reply?: (body: JsonObject) => void): void {
    const r = ++this.requests;
    if (reply) this.replies.set(r, reply);
    this.outputs.push({ kind: "send", message: JSON.stringify({ t: "d", d: { r, a: action, b: body } }) });
  }

  private control(message: JsonObject): void {
    const body = message.d;
    if (message.t === "h" && isObject(body)) this.handshake(body);
    if (message.t === "r" && typeof body === "string") {
      this.outputs.push({ kind: "host", host: body });
      this.drop(false);
    }
    if (message.t === "s") {
      this.outputs.push({ kind: "warn", text: "the server closed this client's connection for good" });
      this.drop(false, true);
    }
    if (message.t === "e") this.outputs.push({ kind: "warn", text: "the server reported a connection error" });
  }

  private handshake(body: JsonObject): void {
    if (typeof body.ts === "number") this.serverTimeOffset = body.ts - this.now();
    if (typeof body.h === "string") this.outputs.push({ kind: "host", host: body.h });
    this.connected = true;
    this.sendAuth();
    this.sendAppCheck();
    for (const key of this.listens.keys()) this.sendListen(key);
    for (const put of this.puts) this.sendPut(put);
    for (const get of this.gets) this.sendGet(get);
    const disconnects = this.disconnectPuts;
    this.disconnectPuts = [];
    for (const put of disconnects) this.sendDisconnect(put);
    this.setInfo("serverTimeOffset", this.serverTimeOffset);
    this.setInfo("connected", true);
  }

  private sendAuth(): void {
    const token = this.auth;
    if (token === null) return;
    this.request("auth", { cred: token }, ({ s }) => {
      if (s !== "ok" && this.auth === token) this.drop(true);
    });
  }

  private sendAppCheck(): void {
    const token = this.appCheck;
    if (token === null) return;
    this.request("appcheck", { token }, ({ s }) => {
      if (s !== "ok") this.outputs.push({ kind: "warn", text: "the database refused the App Check token" });
    });
  }

  private data(message: JsonObject): void {
    const body = message.b;
    if (typeof message.r === "number") {
      const reply = this.replies.get(message.r);
      this.replies.delete(message.r);
      reply?.(isObject(body) ? body : {});
      return;
    }
    if (!isObject(body)) return;
    const path = parsePath(typeof body.p === "string" ? body.p : "");
    const tag = typeof body.t === "number" ? body.t : null;
    switch (message.a) {
      case "d":
        this.applyServer(path, nodeFromJson(body.d ?? null), tag);
        this.refresh([path]);
        break;
      case "m": {
        const changed = entriesOf(body.d).map(([key, value]): [Path, Node] => [
          [...path, ...parsePath(key)],
          nodeFromJson(value),
        ]);
        for (const [at, node] of changed) this.applyServer(at, node, tag);
        this.refresh(changed.map(([at]) => at));
        break;
      }
      case "c": {
        const wires = Array.isArray(body.q) ? body.q : isObject(body.q) ? [body.q] : [];
        const ids = wires.length > 0 ? wires.map((wire) => wireId(wire as { [key: string]: Json })) : ["default"];
        for (const id of ids) this.revoke(targetKey(path, id), statusError("permission_denied"));
        break;
      }
      case "ac":
        this.drop(true);
        break;
      case "apc":
        this.outputs.push({ kind: "appCheck" });
        break;
    }
  }

  private sendListen(key: string): void {
    const listen = this.listens.get(key);
    if (!listen) return;
    const target = [...this.targets.values()].find(
      (known) => known.server !== null && this.listenKey(known) === key,
    );
    this.request("q", { ...this.listenBody(listen), h: (target?.server ?? EMPTY).hash() }, ({ s, d }) => {
      if (this.listens.get(key) !== listen) return;
      if (s !== "ok") {
        this.revoke(key, statusError(String(s)));
        return;
      }
      if (isObject(d) && Array.isArray(d.w) && d.w.includes("no_index")) {
        this.outputs.push({
          kind: "warn",
          text: `add ".indexOn" at ${joinPath(listen.path)} to the rules: the query downloads everything`,
        });
      }
      for (const known of this.targets.values()) {
        if (this.sourceOf(known) === key) known.server ??= EMPTY;
      }
      this.refresh([listen.path]);
    });
  }

  private listenBody({ path, query, tag }: Listen): JsonObject {
    return tag === null ? { p: joinPath(path) } : { p: joinPath(path), q: wireQuery(query), t: tag };
  }

  private sendPut(put: Put): void {
    put.sent = true;
    const body: JsonObject = { p: put.path, d: put.data };
    if (put.hash !== null) body.h = put.hash;
    this.request(put.action, body, ({ s }) => {
      if (!this.puts.includes(put)) return;
      this.puts = this.puts.filter((other) => other !== put);
      put.done(String(s));
    });
  }

  private sendGet(get: Get): void {
    this.request("g", { p: joinPath(get.path), q: wireQuery(get.query) }, ({ s, d }) => {
      if (!this.gets.includes(get)) return;
      this.gets = this.gets.filter((other) => other !== get);
      const error = s === "ok" ? null : statusError(String(s));
      const node = error ? EMPTY : select(get.query, nodeFromJson(d ?? null));
      this.run(() => get.done(error, node));
    });
  }

  private sendDisconnect(put: DisconnectPut): void {
    this.request(put.action, { p: put.path, d: put.data }, ({ s }) => put.done(String(s)));
  }

  private isInfo(path: Path): boolean {
    return path[0] === INFO;
  }

  private setInfo(key: string, value: Json): void {
    const path = [INFO, key];
    this.info = this.info.with([key], nodeFromJson(value));
    for (const target of this.targets.values()) {
      if (this.isInfo(target.path)) target.server = this.info.at(target.path.slice(1));
    }
    this.refresh([path]);
  }

  private wholePaths(): Path[] {
    return [...this.targets.values()]
      .filter(({ path, query }) => loadsEverything(query) && !this.isInfo(path))
      .map(({ path }) => path);
  }

  private sourceOf({ path, query, id }: Target): string {
    const covering = this.wholePaths()
      .filter((whole) => startsWith(path, whole))
      .sort((a, b) => a.length - b.length)[0];
    if (covering) return targetKey(covering, "default");
    return targetKey(path, loadsEverything(query) ? "default" : id);
  }

  private listenKey(target: Target): string | null {
    const source = this.sourceOf(target);
    const own = targetKey(target.path, loadsEverything(target.query) ? "default" : target.id);
    return source === own ? own : null;
  }

  private syncListens(): void {
    const wanted = new Map<string, Target>();
    for (const target of this.targets.values()) {
      const key = this.isInfo(target.path) ? null : this.listenKey(target);
      if (key !== null && !wanted.has(key)) wanted.set(key, target);
    }
    for (const [key, { path, query }] of wanted) {
      if (this.listens.has(key)) continue;
      this.listens.set(key, { path, query, tag: loadsEverything(query) ? null : ++this.lastId });
      if (this.connected) this.sendListen(key);
      this.connect();
    }
    for (const [key, listen] of this.listens) {
      if (wanted.has(key)) continue;
      this.listens.delete(key);
      if (this.connected) this.request("n", this.listenBody(listen));
    }
  }

  private revoke(key: string, error: FirebaseError): void {
    if (!this.listens.has(key)) return;
    const refused = [...this.targets].filter(
      ([, target]) => !this.isInfo(target.path) && this.listenKey(target) === key,
    );
    for (const [known, target] of refused) this.cancelTarget(known, target, error);
    this.listens.delete(key);
    this.syncListens();
  }

  private cancelTarget(key: string, target: Target, error: FirebaseError): void {
    for (const listener of target.listeners) this.run(() => listener.cancel(error));
    target.listeners.clear();
    this.saved.delete(key);
    this.targets.delete(key);
  }

  private keep(key: string, target: Target): void {
    if (!this.remembers || target.server === null || this.isInfo(target.path)) return;
    this.saved.delete(key);
    this.saved.set(key, target.server);
  }

  private forget(key: string, target: Target): void {
    this.keep(key, target);
    this.targets.delete(key);
  }

  private savedAbove(path: Path): Node | null {
    for (let length = path.length; length >= 0; length--) {
      const saved = this.saved.get(targetKey(path.slice(0, length), "default"));
      if (saved) return saved.at(path.slice(length));
    }
    return null;
  }

  private seed(path: Path, key: string): Node | null {
    if (this.isInfo(path)) return this.info.at(path.slice(1));
    return this.wholeAt(path) ?? (this.remembers ? (this.saved.get(key) ?? this.savedAbove(path)) : null);
  }

  private wholeAt(path: Path): Node | null {
    for (const target of this.targets.values()) {
      if (target.server !== null && loadsEverything(target.query) && startsWith(path, target.path)) {
        return target.server.at(path.slice(target.path.length));
      }
    }
    return null;
  }

  private completeAt(path: Path, query: QueryParams): Node | null {
    if (this.isInfo(path)) return this.info.at(path.slice(1));
    return this.targets.get(targetKey(path, queryId(query)))?.server ?? this.wholeAt(path);
  }

  private local(path: Path, skip: (write: Write) => boolean = () => false): Node {
    return this.overlay(path, this.wholeAt(path) ?? EMPTY, {}, (write) => !skip(write)).node;
  }

  private overlay(
    path: Path,
    server: Node | null,
    query: QueryParams,
    counts: (write: Write) => boolean = (write) => write.visible,
  ): View {
    let node = server ?? EMPTY;
    let complete = server !== null;
    const known = new Set<string>();
    for (const write of this.writes) {
      if (!counts(write)) continue;
      if (startsWith(path, write.path)) {
        node = write.node.at(path.slice(write.path.length));
        complete = true;
      } else if (startsWith(write.path, path)) {
        const inside = write.path.slice(path.length);
        if (inside.length === 1 && inside[0] !== ".priority") known.add(inside[0]);
        if (complete || known.has(inside[0])) node = node.with(inside, write.node);
      }
    }
    return { node: select(query, node), complete };
  }

  private viewOf(target: Target): View {
    return this.overlay(target.path, target.server, target.query);
  }

  private applyServer(path: Path, node: Node, tag: number | null): void {
    for (const [key, target] of this.targets) {
      if (this.isInfo(target.path)) continue;
      const listen = this.listens.get(key);
      if ((listen?.tag ?? null) !== tag) continue;
      if (startsWith(target.path, path)) target.server = node.at(target.path.slice(path.length));
      else if (target.server !== null && startsWith(path, target.path)) {
        target.server = target.server.with(path.slice(target.path.length), node);
      }
    }
  }

  private refresh(paths: Path[]): void {
    for (const target of this.targets.values()) {
      if (!paths.some((path) => overlaps(path, target.path))) continue;
      const before = target.view;
      target.view = this.viewOf(target);
      this.emitChanges(target, before);
    }
  }

  private emit(target: Target, listener: EngineListener, event: EngineEvent): void {
    this.run(() => {
      if (target.listeners.has(listener)) listener.event(event);
    });
  }

  private emitChanges(target: Target, before: View): void {
    const { node, complete } = target.view;
    const events: EngineEvent[] = [];
    if (node !== before.node) {
      const query = target.query;
      const old = before.node.children;
      const removed = [...old].filter(([key]) => !node.children.has(key));
      const added = new Map<string, Node>();
      const moved = new Map<string, Node>();
      const changed = new Map<string, Node>();
      for (const [key, child] of node.children) {
        const previous = old.get(key);
        if (!previous) added.set(key, child);
        else if (previous !== child && !previous.equals(child)) {
          changed.set(key, child);
          if (movesBetween(query, previous, child)) moved.set(key, child);
        }
      }
      const gone = removed.length === 0 ? [] : sortedEntries(query, new Node(null, null, new Map(removed)));
      for (const [key, child] of gone) events.push({ type: "child_removed", key, node: child, previous: null });
      const order: Entry[] = added.size + changed.size === 0 ? [] : sortedEntries(query, node);
      const push = (type: EventType, children: Map<string, Node>) => {
        order.forEach(([key, child], i) => {
          if (children.has(key)) events.push({ type, key, node: child, previous: order[i - 1]?.[0] ?? null });
        });
      };
      push("child_added", added);
      push("child_moved", moved);
      push("child_changed", changed);
    }
    if (complete && (!before.complete || events.length > 0 || !node.sameShell(before.node))) {
      events.push({ type: "value", key: null, node, previous: null });
    }
    for (const event of events) {
      for (const listener of target.listeners) {
        if (listener.type === event.type) this.emit(target, listener, event);
      }
    }
  }

  private write(action: "p" | "m", path: Path, data: Json, changes: [Path, Node][], done: Done): void {
    const id = ++this.lastId;
    const paths = changes.map(([at]) => at);
    for (const at of paths) this.overrideTransactions(at);
    for (const [at, node] of changes) this.addWrite(id, at, node, true);
    this.put({
      action,
      path: joinPath(path),
      data,
      hash: null,
      writeId: id,
      sent: false,
      done: (status) => {
        this.writes = this.writes.filter((write) => write.id !== id);
        this.refresh(paths);
        this.finish(done, status);
        this.pumpTransactions();
      },
    });
    this.refresh(paths);
  }

  private addWrite(id: number, path: Path, raw: Node, visible: boolean): Node {
    const node = raw.resolve(this.local(path), this.serverTime());
    this.writes.push({ id, path, node, visible });
    return node;
  }

  private put(put: Put): void {
    this.puts.push(put);
    if (this.connected) this.sendPut(put);
    this.connect();
  }

  private overrideTransactions(path: Path): void {
    for (const transaction of [...this.transactions]) {
      if (!overlaps(path, transaction.path)) continue;
      transaction.overridden = true;
      if (transaction.status === "ready") this.endTransaction(transaction, statusError("set"), false, EMPTY);
    }
  }

  private compute(transaction: Transaction): void {
    this.dropWrite(transaction);
    transaction.status = "computing";
    transaction.input = this.transactionInput(transaction);
    const input = transaction.input.toJson();
    this.run(() => {
      let output: Json | undefined;
      try {
        output = transaction.update(input);
      } catch (error) {
        const failure = error instanceof FirebaseError ? error : statusError("update_failed");
        this.endTransaction(transaction, failure, false, EMPTY);
        return;
      }
      this.computed(transaction, output);
    });
  }

  private computed(transaction: Transaction, output: Json | undefined): void {
    if (!this.transactions.includes(transaction)) return;
    if (transaction.overridden) {
      this.endTransaction(transaction, statusError("set"), false, EMPTY);
      return;
    }
    if (output === undefined) {
      this.endTransaction(transaction, null, false, transaction.input);
      return;
    }
    const raw = nodeFromJson(output, transaction.input.priority);
    transaction.writeId = ++this.lastId;
    transaction.data = raw.toJson(true);
    transaction.status = "ready";
    transaction.output = this.addWrite(transaction.writeId, transaction.path, raw, transaction.applyLocally);
    this.refresh([transaction.path]);
    this.pumpTransactions();
  }

  private transactionInput(transaction: Transaction): Node {
    const later = this.transactions.slice(this.transactions.indexOf(transaction)).map(({ writeId }) => writeId);
    return this.local(transaction.path, (write) => later.includes(write.id));
  }

  private pumpTransactions(): void {
    this.transactions.forEach((transaction, i) => {
      if (transaction.status !== "ready") return;
      const blocked = this.transactions.slice(0, i).some((earlier) => overlaps(earlier.path, transaction.path));
      if (blocked) return;
      const input = this.transactionInput(transaction);
      if (input.equals(transaction.input)) this.sendTransaction(transaction);
      else this.compute(transaction);
    });
  }

  private sendTransaction(transaction: Transaction): void {
    transaction.status = "sent";
    this.put({
      action: "p",
      path: joinPath(transaction.path),
      data: transaction.data,
      hash: transaction.input.hash(),
      writeId: transaction.writeId,
      sent: false,
      done: (status) => {
        if (status === "ok") this.endTransaction(transaction, null, true, transaction.output);
        else if (status !== "datastale") this.endTransaction(transaction, statusError(status), false, EMPTY);
        else if (transaction.overridden) this.endTransaction(transaction, statusError("set"), false, EMPTY);
        else if (++transaction.attempts >= MAX_TRANSACTION_ATTEMPTS) {
          this.endTransaction(transaction, statusError("maxretry"), false, EMPTY);
        } else this.compute(transaction);
      },
    });
  }

  private dropWrite(transaction: Transaction): void {
    if (transaction.writeId === 0) return;
    this.writes = this.writes.filter((write) => write.id !== transaction.writeId);
    transaction.writeId = 0;
  }

  private endTransaction(
    transaction: Transaction,
    error: FirebaseError | null,
    committed: boolean,
    node: Node,
  ): void {
    if (!this.transactions.includes(transaction)) return;
    this.dropWrite(transaction);
    this.transactions = this.transactions.filter((other) => other !== transaction);
    this.refresh([transaction.path]);
    this.run(() => transaction.done(error, committed, node));
    this.removeListener(transaction.path, {}, transaction.listener);
    this.pumpTransactions();
  }
}
