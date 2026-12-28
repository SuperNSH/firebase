import { Storage } from "nsh";
import {
  cacheRoom,
  CODES,
  connectSocket,
  type FirebaseApp,
  FirebaseError,
  log,
  newestThatFit,
  removeSavedWithoutWrites,
  toFirebaseError,
  tokenSubject,
  utf8Length,
  WIRE_CODES,
} from "../core";
import { type Endpoint, isFirebaseHost, longPollUrl, socketUrl } from "./endpoint";
import { type Output, SyncEngine } from "./engine";
import { longPollingForced, openLongPoll } from "./long-poll";
import type { Node, Path } from "./node";
import type { QueryParams } from "./query";

export interface DatabaseSocket {
  read(): Promise<unknown>;
  write(text: string): Promise<void>;
  close(): Promise<void>;
}

export type OpenSocket = (url: string) => Promise<DatabaseSocket>;

const MIN_DELAY_MS = 1_000;
const MAX_DELAY_MS = 300_000;
const DELAY_GROWTH = 1.3;
const STEADY_MS = 30_000;
const CONNECT_TIMEOUT_MS = 30_000;
const PING_MS = 45_000;
const GET_CONNECT_MS = 3_000;
const GET_TIMEOUT_MS = 30_000;
const SAVE_DELAY_MS = 500;
const MAX_FRAME_CHARS = 16_384;
// why: NSH Storage holds 5 MiB for the whole app.
const MAX_SAVED_CHARS = 2 * 1024 * 1024;
const PING = JSON.stringify({ t: "c", d: { t: "p", d: {} } });
const FATAL: readonly string[] = [CODES.accessDenied, CODES.unavailable];

export const openSocket: OpenSocket = (url) => connectSocket(url);

export function splitFrames(message: string): string[] {
  if (message.length <= MAX_FRAME_CHARS) return [message];
  const parts: string[] = [];
  for (let start = 0; start < message.length; ) {
    let end = Math.min(start + MAX_FRAME_CHARS, message.length);
    const last = message.charCodeAt(end - 1);
    if (end < message.length && last >= 0xd800 && last <= 0xdbff) end -= 1;
    parts.push(message.slice(start, end));
    start = end;
  }
  return [String(parts.length), ...parts];
}

export { tokenSubject };

export function fittedText({ nodes, writes }: ReturnType<SyncEngine["save"]>, room: number): string {
  const lengths = nodes.map((node) => utf8Length(JSON.stringify(node)));
  const empty = utf8Length(JSON.stringify({ nodes: [], writes }));
  const first = newestThatFit(lengths, Math.max(0, room - empty));
  return JSON.stringify({ nodes: nodes.slice(first), writes });
}

export class DatabaseLink {
  private readonly engine = new SyncEngine(() => Date.now());
  private readonly stops: (() => void)[];
  private socket: DatabaseSocket | null = null;
  private writing: Promise<void> = Promise.resolve();
  private host: string;
  private run = 0;
  private busy = false;
  private paused = false;
  private disposed = false;
  private flushing = false;
  private forceToken = false;
  private delayMs = MIN_DELAY_MS;
  private attemptedAt = 0;
  private connectedAt: number | null = null;
  private retry: ReturnType<typeof setTimeout> | undefined;
  private deadline: ReturnType<typeof setTimeout> | undefined;
  private pinger: ReturnType<typeof setInterval> | undefined;
  private awaitingPong = false;
  private answersPings = false;
  private saving: ReturnType<typeof setTimeout> | undefined;
  private savedFor: string | null = null;
  private maxSavedChars = MAX_SAVED_CHARS;

  constructor(
    private readonly app: FirebaseApp,
    private readonly endpoint: Endpoint,
    private readonly manualToken: () => string | null,
    private readonly open: OpenSocket,
  ) {
    this.host = endpoint.host;
    this.stops = [
      app.onAuthTokenChanged((token) => this.tokenChanged(token)),
      app.onDelete(() => this.dispose()),
    ];
  }

  get serverTimeOffset(): number {
    return this.engine.serverTimeOffset;
  }

  act<T>(work: (engine: SyncEngine) => T): T {
    if (this.disposed) this.app.assertActive();
    const result = work(this.engine);
    this.flush();
    return result;
  }

  tokenChanged(token: string | null): void {
    const current = this.manualToken() ?? token;
    this.act((engine) => engine.changeAuth(current));
    if (this.savedFor !== null && this.savedFor !== tokenSubject(current)) void this.switchUser(current);
  }

  goOffline(): void {
    this.paused = true;
    this.lost(this.run);
  }

  goOnline(): void {
    this.paused = false;
    this.delayMs = MIN_DELAY_MS;
    this.start();
  }

  get(path: Path, query: QueryParams): Promise<Node> {
    return new Promise((resolve, reject) => {
      let giveUp: ReturnType<typeof setTimeout> | undefined;
      const cancel = this.act((engine) =>
        engine.get(path, query, (error, node) => {
          clearTimeout(giveUp);
          if (error) reject(error);
          else resolve(node);
        }),
      );
      const abandon = () => {
        cancel();
        const saved = this.engine.remembers ? this.engine.cached(path, query) : null;
        if (saved) resolve(saved);
        else reject(new FirebaseError(WIRE_CODES.database.unavailable, "the client is offline"));
      };
      giveUp = setTimeout(() => {
        if (!this.engine.connected) abandon();
        else giveUp = setTimeout(abandon, GET_TIMEOUT_MS);
      }, GET_CONNECT_MS);
    });
  }

  async persist(enabled: boolean): Promise<void> {
    if (enabled === this.engine.remembers) return;
    this.engine.remembers = enabled;
    if (enabled) {
      await this.load(await this.authToken(false).catch(() => this.app.announcedAuthToken() ?? null));
      return;
    }
    clearTimeout(this.saving);
    const key = this.storageKey();
    this.savedFor = null;
    this.engine.forgetSaved();
    if (key !== null) await Storage.removeItem(key);
  }

  limitSaved(chars: number): void {
    this.maxSavedChars = Math.min(chars, MAX_SAVED_CHARS);
    this.scheduleSave();
  }

  dispose(): void {
    if (this.disposed) return;
    this.engine.fail(new FirebaseError(CODES.appDeleted, "the app was deleted"));
    this.paused = true;
    this.lost(this.run);
    this.disposed = true;
    clearTimeout(this.saving);
    for (const stop of this.stops) stop();
  }

  private flush(): void {
    if (this.flushing) return;
    this.flushing = true;
    try {
      for (let outputs = this.engine.take(); outputs.length > 0; outputs = this.engine.take()) {
        for (const output of outputs) this.handle(output);
      }
    } finally {
      this.flushing = false;
    }
    this.scheduleSave();
  }

  private handle(output: Output): void {
    switch (output.kind) {
      case "send":
        for (const frame of splitFrames(output.message)) this.send(frame);
        break;
      case "connect":
        this.start();
        break;
      case "drop":
        if (output.refreshToken) this.forceToken = true;
        this.lost(this.run);
        if (output.stop) this.engine.fail(new FirebaseError(WIRE_CODES.database.unavailable, "the server refused this client"));
        break;
      case "host":
        if (isFirebaseHost(this.endpoint.host) && isFirebaseHost(output.host)) this.host = output.host;
        break;
      case "appCheck":
        void this.refreshAppCheck();
        break;
      case "warn":
        log("warn", "database", output.text);
        break;
      case "run":
        try {
          output.run();
        } catch {
          log("error", "database", "a database callback threw");
        }
        break;
    }
  }

  private start(): void {
    if (this.paused || this.disposed || this.busy || this.retry !== undefined) return;
    void this.connect();
  }

  private async connect(): Promise<void> {
    const run = ++this.run;
    this.busy = true;
    this.attemptedAt = Date.now();
    this.deadline = setTimeout(() => this.lost(run), CONNECT_TIMEOUT_MS);
    try {
      const auth = await this.authToken(this.forceToken);
      const appCheck = await this.app.appCheckToken().catch(() => null);
      if (run !== this.run) return;
      this.forceToken = false;
      this.engine.setCredentials(auth, appCheck);
      const socket = await this.openFatally();
      if (run !== this.run) {
        await socket.close();
        return;
      }
      this.socket = socket;
      this.writing = Promise.resolve();
      await this.readAll(run, socket);
      this.lost(run);
    } catch (error) {
      this.lost(run, error instanceof FatalError ? error.reason : undefined);
    }
  }

  private async openFatally(): Promise<DatabaseSocket> {
    try {
      if (longPollingForced()) return openLongPoll(longPollUrl(this.endpoint, this.host));
      return await this.open(socketUrl(this.endpoint, this.host));
    } catch (error) {
      const reason = toFirebaseError(error);
      throw FATAL.includes(reason.code) ? new FatalError(reason) : reason;
    }
  }

  private async readAll(run: number, socket: DatabaseSocket): Promise<void> {
    for (;;) {
      const message = await socket.read();
      if (message === null || run !== this.run) return;
      if (typeof message !== "string") continue;
      if (this.awaitingPong) {
        this.awaitingPong = false;
        this.answersPings = true;
      }
      const wasConnected = this.engine.connected;
      this.engine.receive(message);
      if (!wasConnected && this.engine.connected) this.settled(run);
      this.flush();
    }
  }

  private settled(run: number): void {
    log("debug", "database", "connected");
    clearTimeout(this.deadline);
    this.connectedAt = Date.now();
    this.awaitingPong = false;
    this.answersPings = false;
    this.pinger = setInterval(() => {
      if (this.awaitingPong && this.answersPings) {
        this.lost(run);
        return;
      }
      this.awaitingPong = true;
      this.send(PING);
    }, PING_MS);
  }

  private send(text: string): void {
    const { socket, run } = this;
    if (!socket) return;
    this.writing = this.writing.then(() => socket.write(text)).catch(() => this.lost(run));
  }

  private lost(run: number, fatal?: FirebaseError): void {
    if (run !== this.run) return;
    log("debug", "database", "disconnected");
    this.run += 1;
    this.busy = false;
    clearTimeout(this.deadline);
    clearTimeout(this.retry);
    clearInterval(this.pinger);
    this.retry = undefined;
    const socket = this.socket;
    this.socket = null;
    if (socket) socket.close().catch(() => {});
    this.engine.lost();
    if (fatal) {
      log("error", "database", fatal.message);
      this.engine.fail(fatal);
    } else if (!this.paused && !this.disposed) this.scheduleRetry();
    this.flush();
  }

  private scheduleRetry(): void {
    const now = Date.now();
    if (this.connectedAt !== null && now - this.connectedAt > STEADY_MS) this.delayMs = MIN_DELAY_MS;
    this.connectedAt = null;
    const wait = Math.random() * Math.max(0, this.delayMs - (now - this.attemptedAt));
    this.delayMs = Math.min(MAX_DELAY_MS, this.delayMs * DELAY_GROWTH);
    this.retry = setTimeout(() => {
      this.retry = undefined;
      this.start();
    }, wait);
  }

  private async authToken(forceRefresh: boolean): Promise<string | null> {
    return this.manualToken() ?? (await this.app.authToken(forceRefresh));
  }

  private async refreshAppCheck(): Promise<void> {
    const token = await this.app.appCheckToken({ forceRefresh: true }).catch(() => null);
    if (token !== null && !this.disposed) this.act((engine) => engine.changeAppCheck(token));
  }

  private storagePrefix(): string {
    const { host, namespace } = this.endpoint;
    return `nsh.firebase.database.${this.app.name}.${host}.${namespace ?? ""}.`;
  }

  private storageKey(): string | null {
    if (this.savedFor === null) return null;
    return this.storagePrefix() + this.savedFor;
  }

  private async switchUser(token: string | null): Promise<void> {
    const previous = this.storageKey();
    await this.load(token);
    const current = this.storageKey();
    if (previous === null || current === null || previous === current) return;
    await Storage.removeItem(previous);
    await removeSavedWithoutWrites(this.storagePrefix(), current);
  }

  private async load(token: string | null): Promise<void> {
    this.engine.forgetSaved();
    this.savedFor = tokenSubject(token);
    const key = this.storageKey();
    if (key === null) return;
    try {
      const saved = JSON.parse((await Storage.getItem(key)) ?? "null") as ReturnType<SyncEngine["save"]> | null;
      if (saved && !this.disposed) this.act((engine) => engine.restore(saved.nodes, saved.writes));
    } catch {
      log("warn", "database", "the saved data could not be read");
    }
  }

  private scheduleSave(): void {
    if (!this.engine.remembers || this.saving !== undefined || this.savedFor === null) return;
    this.saving = setTimeout(() => {
      this.saving = undefined;
      void this.save();
    }, SAVE_DELAY_MS);
  }

  private async save(): Promise<void> {
    const key = this.storageKey();
    if (key === null) return;
    const state = this.engine.save();
    try {
      await Storage.setItem(key, fittedText(state, await cacheRoom(key, this.maxSavedChars)));
    } catch {
      log("warn", "database", "the data could not be saved on this device");
    }
  }
}

class FatalError extends Error {
  constructor(readonly reason: FirebaseError) {
    super(reason.message);
  }
}
