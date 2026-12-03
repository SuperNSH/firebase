import { cleanup, signal } from "nsh";
import {
  CODES,
  FirebaseError,
  databaseBaseUrl,
  getApp,
  joinUrl,
  toFirebaseError,
  type FirebaseApp,
} from "../core";
import { pushId } from "./push";
import {
  encodeComponent,
  encodeQuery,
  isEmptyQuery,
  parseOrder,
  sortChildren,
  type Json,
  type QueryParams,
} from "./query";
import { startListen, type ListenHandle, type ListenStatus, type Listener } from "./listener";

export interface TransactionResult {
  committed: boolean;
  snapshot: Json | null;
}

const MAX_TRANSACTION_ATTEMPTS = 25;

export class Database {
  readonly baseUrl: string;
  private authToken: string | null = null;

  constructor(readonly app: FirebaseApp) {
    const base = databaseBaseUrl(app.options);
    if (!base) {
      throw new FirebaseError(
        CODES.invalidArgument,
        "the app has no databaseURL and no database emulator",
      );
    }
    this.baseUrl = base;
  }

  setAuthToken(token: string | null): void {
    this.authToken = token;
  }

  auth(): string | null {
    return this.authToken;
  }

  ref(path = ""): DatabaseReference {
    return new DatabaseReference(this, path.replace(/^\/+|\/+$/g, ""), {});
  }
}

const databases = new Map<FirebaseApp, Database>();

export function getDatabase(app: FirebaseApp = getApp()): Database {
  let db = databases.get(app);
  if (!db) {
    db = new Database(app);
    databases.set(app, db);
  }
  return db;
}

interface DatabaseResponse {
  status: number;
  ok: boolean;
  text: string;
  header(name: string): string | null;
}

async function request(url: string, init?: RequestInit): Promise<DatabaseResponse> {
  let response: Response;
  try {
    response = await fetch(url, init);
  } catch (error) {
    throw toFirebaseError(error);
  }
  const headers = response.headers;
  return {
    status: response.status,
    ok: response.ok,
    text: await response.text(),
    header(name: string): string | null {
      return headers.get(name);
    },
  };
}

function mapStatus(response: DatabaseResponse): DatabaseResponse {
  const status = response.status;
  if (status >= 200 && status < 300) return response;
  let message = response.text;
  try {
    const body = JSON.parse(message) as Record<string, unknown>;
    if (body && typeof body.error === "string") message = body.error;
  } catch {
  }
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
  } catch (error) {
    throw new FirebaseError(CODES.network, `the database sent invalid JSON: ${error}`);
  }
}

export class DatabaseReference {
  child(path: string): DatabaseReference {
    const trimmed = path.replace(/^\/+|\/+$/g, "");
    const full = this.path === "" ? trimmed : trimmed === "" ? this.path : `${this.path}/${trimmed}`;
    return new DatabaseReference(this.db, full, this.query);
  }

  async get(): Promise<Json | null> {
    const params = isEmptyQuery(this.query) ? [] : encodeQuery(this.query);
    const response = mapStatus(await request(this.urlOf(params)));
    let value = parseOptional(response.text);
    if (value !== null && !isEmptyQuery(this.query)) {
      value = sortChildren(value, parseOrder(this.query.orderBy as string));
    }
    return value;
  }

  async set(value: Json): Promise<void> {
    mapStatus(
      await request(this.plainUrl(), { method: "PUT", body: JSON.stringify(value) }),
    );
  }

  async update(value: Record<string, Json>): Promise<void> {
    mapStatus(await request(this.plainUrl(), { method: "PATCH", body: JSON.stringify(value) }));
  }

  async remove(): Promise<void> {
    mapStatus(await request(this.plainUrl(), { method: "DELETE" }));
  }

  async push(value: Json): Promise<string> {
    const id = pushId(Date.now());
    await this.child(id).set(value);
    return id;
  }

  async transaction(
    apply: (current: Json | null) => Json | undefined,
  ): Promise<TransactionResult> {
    const url = this.plainUrl();
    for (let round = 0; round < MAX_TRANSACTION_ATTEMPTS; round++) {
      const read = mapStatus(await request(url, { headers: { "X-Firebase-ETag": "true" } }));
      const etag = read.header("etag");
      if (!etag) {
        throw new FirebaseError(CODES.network, "the database sent no ETag for the transaction read");
      }
      const current = parseOptional(read.text);
      const next = apply(current);
      if (next === undefined) {
        return { committed: false, snapshot: current };
      }
      const write = await request(url, {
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
    return { committed: false, snapshot: await this.get() };
  }

  orderByChild(key: string): DatabaseReference {
    return this.withQuery({ orderBy: key });
  }

  orderByKey(): DatabaseReference {
    return this.orderByChild("$key");
  }

  orderByValue(): DatabaseReference {
    return this.orderByChild("$value");
  }

  startAt(value: Json): DatabaseReference {
    return this.withQuery({ startAt: value });
  }

  endAt(value: Json): DatabaseReference {
    return this.withQuery({ endAt: value });
  }

  equalTo(value: Json): DatabaseReference {
    return this.withQuery({ equalTo: value });
  }

  limitToFirst(count: number): DatabaseReference {
    return this.withQuery({ limitToFirst: count });
  }

  limitToLast(count: number): DatabaseReference {
    return this.withQuery({ limitToLast: count });
  }

  listen(listener: Listener): ListenHandle {
    this.streamUrl();
    return startListen({
      url: () => this.streamUrl(),
      listener,
    });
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

  constructor(
    readonly db: Database,
    readonly path: string,
    readonly query: QueryParams,
  ) {}

  private withQuery(change: Partial<QueryParams>): DatabaseReference {
    return new DatabaseReference(this.db, this.path, { ...this.query, ...change });
  }

  private urlOf(params: [string, string][]): string {
    const path = this.path === "" ? "" : this.path.split("/").map(encodeComponent).join("/");
    let url = joinUrl(this.db.baseUrl, `${path}.json`);
    const query = [...params];
    const auth = this.db.auth();
    if (auth) query.push(["auth", auth]);
    if (query.length > 0) {
      url += `?${query.map(([name, value]) => `${name}=${value}`).join("&")}`;
    }
    return url;
  }

  private plainUrl(): string {
    return this.urlOf([]);
  }

  private streamUrl(): string {
    return this.urlOf(isEmptyQuery(this.query) ? [] : encodeQuery(this.query));
  }
}

export function ref(db: Database, path?: string): DatabaseReference {
  return db.ref(path);
}
