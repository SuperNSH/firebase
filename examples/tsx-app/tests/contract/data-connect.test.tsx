import { describe, expect, test } from "nsh/test";
import caches from "../../../../contract/engine-vectors/data-connect/cache.json";
import errors from "../../../../contract/engine-vectors/data-connect/errors.json";
import timestamps from "../../../../contract/engine-vectors/data-connect/timestamps.json";
import { demoOptions, deleteApp, FirebaseError, initializeApp } from "nsh-firebase/core";
import {
  AnyValue,
  CacheStorage,
  connectDataConnectEmulator,
  DataConnectOperationError,
  type DataConnectSettings,
  defaultSerializer,
  emptySerializer,
  getDataConnect,
  listDeserializer,
  listSerializer,
  nativeFromJson,
  nativeToJson,
  Optional,
  type QueryResult,
  type StreamSocket,
  Timestamp,
} from "nsh-firebase/data-connect";

const SERVICE = "projects/demo-nsh/locations/us-west2/services/nsh";
const CONNECTOR = `${SERVICE}/connectors/movies`;
const SOCKET_URL =
  "ws://127.0.0.1:19399/ws/google.firebase.dataconnect.v1.ConnectorStreamService.Connect/demo-nsh/locations/us-west2/services/nsh";

interface Frame {
  name?: string;
  requestId?: string;
  subscribe?: unknown;
  execute?: unknown;
  resume?: unknown;
  cancel?: unknown;
  headers: Record<string, string>;
}

class FakeSocket implements StreamSocket {
  readonly sent: Frame[] = [];
  isClosed = false;
  private readonly inbox: (string | null)[] = [];
  private waiting: ((message: string | null) => void) | null = null;

  constructor(readonly url: string) {}

  async read(): Promise<string | null> {
    if (this.inbox.length > 0) return this.inbox.shift() ?? null;
    return new Promise((resolve) => {
      this.waiting = resolve;
    });
  }

  async write(text: string): Promise<void> {
    this.sent.push(JSON.parse(text));
  }

  async close(): Promise<void> {
    if (this.isClosed) return;
    this.isClosed = true;
    this.push(null);
  }

  reply(body: unknown): void {
    this.push(JSON.stringify(body));
  }

  private push(message: string | null): void {
    const waiting = this.waiting;
    this.waiting = null;
    if (waiting) waiting(message);
    else this.inbox.push(message);
  }
}

async function until(what: string, check: () => boolean): Promise<void> {
  for (let tries = 0; tries < 800; tries += 1) {
    if (check()) return;
    await new Promise<void>((resolve) => {
      setTimeout(resolve, 5);
    });
  }
  throw new Error(`never happened: ${what}`);
}

const pause = () =>
  new Promise<void>((resolve) => {
    setTimeout(resolve, 50);
  });

let started = 0;

function start(settings: DataConnectSettings = {}) {
  started += 1;
  const app = initializeApp(demoOptions(), `data-connect-${started}`);
  const sockets: FakeSocket[] = [];
  const openSocket = async (url: string) => {
    const socket = new FakeSocket(url);
    sockets.push(socket);
    return socket;
  };
  const config = { connector: "movies", location: "us-west2", service: "nsh" };
  const dataConnect = getDataConnect(config, app, { openSocket, ...settings });
  connectDataConnectEmulator(dataConnect, "127.0.0.1", 19399);
  const socket = async (index: number, frames: number): Promise<FakeSocket> => {
    await until(`socket ${index} with ${frames} frames`, () => (sockets[index]?.sent.length ?? 0) >= frames);
    return sockets[index] as FakeSocket;
  };
  return { app, dataConnect, sockets, socket };
}

interface Request {
  url: string;
  headers: Record<string, string>;
  body: unknown;
}

async function answering<T>(answer: (request: Request) => [number, unknown], run: () => Promise<T>): Promise<T> {
  const real = globalThis.fetch;
  globalThis.fetch = (async (url: string, init: { headers: Record<string, string>; body: string }) => {
    const [status, body] = answer({ url, headers: init.headers, body: JSON.parse(init.body) });
    return new Response(typeof body === "string" ? body : JSON.stringify(body), { status });
  }) as unknown as typeof fetch;
  try {
    return await run();
  } finally {
    globalThis.fetch = real;
  }
}

const codeOf = (error: unknown) => (error as FirebaseError).code;

const tokenOf = (user: string, salt = "s") => `h.${btoa(JSON.stringify({ sub: user }))}.${salt}`;

interface Seen {
  results: unknown[];
  sources: string[];
  errors: string[];
}

function seeing() {
  const seen: Seen = { results: [], sources: [], errors: [] };
  const observer = {
    next: ({ data, source }: QueryResult<unknown, unknown>) => {
      seen.results.push(data);
      seen.sources.push(source);
    },
    error: (error: FirebaseError) => {
      seen.errors.push(error.code);
    },
  };
  return { seen, observer };
}

describe("a data connect operation", () => {
  test("is a POST to its connector", async () => {
    const { app, dataConnect } = start({ sdkType: "generated" });
    app.setAuthTokenProvider(async () => tokenOf("u1"));
    app.setAppCheckTokenProvider(async () => "check-token");
    const requests: Request[] = [];
    const answer = (request: Request): [number, unknown] => {
      requests.push(request);
      return [200, { data: { ok: requests.length } }];
    };
    const [query, mutation] = await answering(answer, async () => [
      await dataConnect.query("ListMovies", { input: "x", big: 2n ** 60n }).execute(),
      await dataConnect.mutation("AddMovie").execute(),
    ]);
    expect([query.data, query.source, mutation.data]).toEqual([{ ok: 1 }, "server", { ok: 2 }]);
    expect(requests.map(({ url }) => url)).toEqual([
      `http://127.0.0.1:19399/v1/${CONNECTOR}:executeQuery`,
      `http://127.0.0.1:19399/v1/${CONNECTOR}:executeMutation`,
    ]);
    expect(requests.map(({ body }) => body)).toEqual([
      { name: CONNECTOR, operationName: "ListMovies", variables: { input: "x", big: "1152921504606846976" } },
      { name: CONNECTOR, operationName: "AddMovie" },
    ]);
    const headers = requests[0]?.headers ?? {};
    expect(headers["X-Firebase-Auth-Token"]).toBe(tokenOf("u1"));
    expect(headers["X-Firebase-AppCheck"]).toBe("check-token");
    expect(headers["X-Firebase-GMPID"]).toBe(app.options.appId);
    expect(headers["X-Goog-Api-Client"]).toContain(" nsh/gen");
  });

  for (const { status, body, code, message, response } of errors) {
    test(`fails with ${code} for ${status} ${JSON.stringify(body)}`, async () => {
      const { dataConnect } = start();
      const error = await answering(
        () => [status, body],
        () => dataConnect.query("Q").execute().catch((thrown) => thrown),
      );
      expect(codeOf(error)).toBe(code);
      expect((error as Error).message).toContain(message);
      if (!response) return;
      const failed = error as DataConnectOperationError;
      expect(failed.response).toEqual({ ...response, rawData: response.data });
    });
  }

  test("is tried again once with a fresh token", async () => {
    const { app, dataConnect } = start();
    let fresh = 0;
    app.setAuthTokenProvider(async (force) => {
      if (force) fresh += 1;
      return tokenOf("u1", String(fresh));
    });
    const accept = ({ headers }: Request): [number, unknown] =>
      headers["X-Firebase-Auth-Token"] === tokenOf("u1", "1") ? [200, { data: 1 }] : [401, {}];
    expect((await answering(accept, () => dataConnect.query("Q").execute())).data).toBe(1);
    const refused = await answering(
      () => [401, {}],
      () => dataConnect.query("Q").execute().catch(codeOf),
    );
    expect([refused, fresh]).toEqual(["data-connect/unauthorized", 2]);
  });

  test("gives up at its timeout or when aborted", async () => {
    const { dataConnect } = start();
    const real = globalThis.fetch;
    globalThis.fetch = (() => new Promise(() => {})) as unknown as typeof fetch;
    try {
      expect(await dataConnect.query("Q").execute({ timeoutMs: 20 }).catch(codeOf)).toBe("core/timeout");
      const controller = new AbortController();
      const aborted = dataConnect.mutation("M").execute({ signal: controller.signal }).catch(codeOf);
      controller.abort();
      expect(await aborted).toBe("core/cancelled");
    } finally {
      globalThis.fetch = real;
    }
  });

  test("goes through its serializer and deserializer", async () => {
    const { dataConnect } = start();
    const settings = {
      serializer: ({ n }: { n: number }) => JSON.stringify({ n: n + 1 }),
      deserializer: (json: string) => (JSON.parse(json) as { n: number }).n * 2,
    };
    const echo = ({ body }: Request): [number, unknown] => [200, { data: (body as { variables: unknown }).variables }];
    const result = await answering(echo, () => dataConnect.query("Q", { n: 1 }, settings).execute());
    expect(result.data).toBe(4);
    const broken = () => {
      throw new Error("secret");
    };
    expect(() => dataConnect.query("Q", { n: 1 }, { serializer: broken })).toThrow("data-connect/codec-failed");
    const unread = await answering(echo, () =>
      dataConnect.query("Q", { n: 1 }, { deserializer: broken }).execute().catch(String),
    );
    expect(unread).toContain("data-connect/codec-failed");
    expect(unread).not.toContain("secret");
  });

  test("one app and connector have one client", () => {
    const { app, dataConnect } = start();
    const config = { connector: "movies", location: "us-west2", service: "nsh" };
    expect(getDataConnect(config, app) === dataConnect).toBe(true);
    expect(getDataConnect({ ...config, connector: "other" }, app) === dataConnect).toBe(false);
  });
});

describe("a live query", () => {
  test("opens one stream and shares one subscription", async () => {
    const { app, dataConnect, socket, sockets } = start();
    app.setAuthTokenProvider(async () => tokenOf("u1"));
    const [first, second] = [seeing(), seeing()];
    const stopFirst = dataConnect.query("List", { a: 1, b: 2 }).subscribe(first.observer);
    const live = await socket(0, 2);
    expect(live.url).toBe(SOCKET_URL);
    const [hello, subscribe] = live.sent as [Frame, Frame];
    expect(hello.name).toBe(CONNECTOR);
    expect(hello.headers["X-Firebase-Auth-Token"]).toBe(tokenOf("u1"));
    expect(subscribe.subscribe).toEqual({ operationName: "List", variables: { a: 1, b: 2 } });
    live.reply({ result: { requestId: subscribe.requestId, data: { n: 1 } } });
    await until("the first result", () => first.seen.results.length === 1);
    const stopSecond = dataConnect.query("List", { b: 2, a: 1 }).subscribe(second.observer);
    await until("the replayed result", () => second.seen.results.length === 1);
    live.reply({ requestId: subscribe.requestId, data: { n: 2 } });
    await until("the second result", () => second.seen.results.length === 2);
    expect([first.seen.results, second.seen.results]).toEqual([
      [{ n: 1 }, { n: 2 }],
      [{ n: 1 }, { n: 2 }],
    ]);
    expect(live.sent.length).toBe(2);
    stopFirst();
    await pause();
    expect(live.isClosed).toBe(false);
    stopSecond();
    await until("the stream closes", () => live.isClosed);
    expect(sockets.length).toBe(1);
  });

  test("carries the other operations", async () => {
    const { dataConnect, socket } = start();
    const { seen, observer } = seeing();
    const query = dataConnect.query("List");
    const stop = query.subscribe(observer);
    const live = await socket(0, 2);
    const added = dataConnect.mutation("Add", { n: 1 }).execute();
    await socket(0, 3);
    const execute = live.sent[2] as Frame;
    expect(execute.execute).toEqual({ operationName: "Add", variables: { n: 1 } });
    live.reply({ requestId: execute.requestId, data: { id: 7 } });
    expect((await added).data).toEqual({ id: 7 });
    const listed = query.execute();
    await socket(0, 4);
    const resume = live.sent[3] as Frame;
    expect([resume.resume, resume.requestId]).toEqual([{}, live.sent[1]?.requestId]);
    live.reply({ requestId: resume.requestId, data: { n: 1 } });
    expect((await listed).data).toEqual({ n: 1 });
    expect(seen.results.length > 0).toBe(true);
    const refused = dataConnect.mutation("Add").execute().catch(codeOf);
    await socket(0, 5);
    live.reply({ error: { requestId: live.sent[4]?.requestId, code: 16, message: "no" } });
    expect(await refused).toBe("data-connect/unauthorized");
    stop();
  });

  test("reconnects, and fails a mutation whose fate is unknown", async () => {
    const { dataConnect, socket } = start();
    const { seen, observer } = seeing();
    const stop = dataConnect.query("List").subscribe(observer);
    const first = await socket(0, 2);
    const mutation = dataConnect.mutation("Add").execute().catch(codeOf);
    const query = dataConnect.query("Get").execute();
    await socket(0, 4);
    await first.close();
    expect(await mutation).toBe("core/network");
    const second = await socket(1, 3);
    const kinds = second.sent.map((frame) => Object.keys(frame).find((key) => key !== "requestId" && key !== "headers"));
    expect(kinds).toEqual(["name", "subscribe", "execute"]);
    second.reply({ requestId: second.sent[2]?.requestId, data: { got: true } });
    second.reply({ requestId: second.sent[1]?.requestId, data: { n: 2 } });
    expect((await query).data).toEqual({ got: true });
    await until("the result", () => seen.results.length === 1);
    expect(seen.errors).toEqual([]);
    stop();
  });

  test("survives an answer with errors and ends when the server says so", async () => {
    const { dataConnect, socket } = start();
    const { seen, observer } = seeing();
    dataConnect.query("List").subscribe(observer);
    const live = await socket(0, 2);
    const { requestId } = live.sent[1] as Frame;
    live.reply({ requestId, data: null, errors: [{ message: "no" }] });
    live.reply({ requestId, data: { n: 1 } });
    live.reply({ requestId, cancelled: true });
    await until("the end", () => seen.errors.length === 2);
    expect(seen).toEqual({
      results: [{ n: 1 }],
      sources: ["server"],
      errors: ["data-connect/partial-error", "core/cancelled"],
    });
    await until("the stream closes", () => live.isClosed);
  });

  test("a connection the server refuses fails everything on it", async () => {
    const { dataConnect, socket } = start();
    const { seen, observer } = seeing();
    dataConnect.query("List").subscribe(observer);
    const live = await socket(0, 2);
    live.reply({ error: { code: 3, message: "no such service" } });
    await until("the error", () => seen.errors.length === 1);
    expect(seen.errors).toEqual(["data-connect/other"]);
  });

  test("a listener that throws does not stop the others", async () => {
    const { dataConnect, socket } = start();
    const { seen, observer } = seeing();
    const query = dataConnect.query("List");
    const stopBad = query.subscribe(() => {
      throw new Error("bad listener");
    });
    const stop = query.subscribe(observer);
    const live = await socket(0, 2);
    live.reply({ requestId: live.sent[1]?.requestId, data: 1 });
    await until("the result", () => seen.results.length === 1);
    stopBad();
    stop();
  });

  test("a refreshed token is sent on, and another user means another connection", async () => {
    const { app, dataConnect, socket, sockets } = start();
    let token = tokenOf("u1");
    app.setAuthTokenProvider(async () => token);
    const stop = dataConnect.query("List").subscribe(() => {});
    const live = await socket(0, 2);
    token = tokenOf("u1", "t");
    app.notifyAuthTokenChanged(token);
    await socket(0, 3);
    expect(Object.keys(live.sent[2] ?? {}).sort()).toEqual(["headers", "requestId"]);
    expect(live.sent[2]?.headers["X-Firebase-Auth-Token"]).toBe(token);
    expect(sockets.length).toBe(1);
    token = tokenOf("u2");
    app.notifyAuthTokenChanged(token);
    const next = await socket(1, 2);
    expect(live.isClosed).toBe(true);
    expect(next.sent[0]?.headers["X-Firebase-Auth-Token"]).toBe(token);
    stop();
  });

  test("ends with the app", async () => {
    const { app, dataConnect, socket } = start();
    const { seen, observer } = seeing();
    dataConnect.query("List").subscribe(observer);
    const live = await socket(0, 2);
    await deleteApp(app);
    await until("the error", () => seen.errors.length === 1);
    dataConnect.query("Other").subscribe(observer);
    await until("the second error", () => seen.errors.length === 2);
    expect(seen.errors).toEqual(["core/app-deleted", "core/app-deleted"]);
    expect(await dataConnect.query("List").execute().catch(codeOf)).toBe("core/app-deleted");
    expect(live.isClosed).toBe(true);
  });
});

describe("the query cache", () => {
  const memory = { cache: { storage: CacheStorage.memory } };
  const only = { fetchPolicy: "cacheOnly" } as const;

  for (const { name, steps } of caches as {
    name: string;
    steps: { write?: string; read?: string; data: unknown; extensions?: unknown }[];
  }[]) {
    test(name, async () => {
      const { dataConnect } = start(memory);
      for (const { write, read, data, extensions } of steps) {
        if (write) {
          const query = dataConnect.query(write);
          await answering(() => [200, { data, extensions }], () => query.execute({ fetchPolicy: "serverOnly" }));
        } else {
          const result = await dataConnect.query(read ?? "").execute(only).catch(codeOf);
          const shown = typeof result === "string" ? result : { data: result.data, source: result.source };
          expect(shown).toEqual(data === null ? "data-connect/cache-miss" : { data, source: "cache" });
        }
      }
    });
  }

  test("answers until its time is up, unless told otherwise", async () => {
    const { dataConnect } = start(memory);
    const query = dataConnect.query("List");
    let asked = 0;
    const run = async (ttl: number, fetchPolicy: "preferCache" | "serverOnly") => {
      const answer = (): [number, unknown] => {
        asked += 1;
        return [200, { data: { asked }, extensions: { ttl } }];
      };
      const { data, source } = await answering(answer, () => query.execute({ fetchPolicy }));
      return [source, data];
    };
    expect(await run(600, "preferCache")).toEqual(["server", { asked: 1 }]);
    expect(await run(600, "preferCache")).toEqual(["cache", { asked: 1 }]);
    expect(await run(0, "serverOnly")).toEqual(["server", { asked: 2 }]);
    await pause();
    expect((await query.execute(only)).data).toEqual({ asked: 2 });
    expect(await run(600, "preferCache")).toEqual(["server", { asked: 3 }]);
  });

  test("belongs to one user", async () => {
    const { app, dataConnect } = start(memory);
    let token = tokenOf("u1");
    app.setAuthTokenProvider(async () => token);
    const query = dataConnect.query("List");
    await answering(() => [200, { data: { n: 1 } }], () => query.execute({ fetchPolicy: "serverOnly" }));
    token = tokenOf("u2");
    expect(await query.execute(only).catch(codeOf)).toBe("data-connect/cache-miss");
    token = tokenOf("u1");
    expect((await query.execute(only)).data).toEqual({ n: 1 });
  });

  test("a failed answer leaves it alone", async () => {
    const { dataConnect } = start(memory);
    const query = dataConnect.query("List");
    const body = { data: { n: 1 }, errors: [{ message: "no" }] };
    await answering(() => [200, body], () => query.execute().catch(() => {}));
    expect(await query.execute(only).catch(codeOf)).toBe("data-connect/cache-miss");
  });

  test("tells a live query of an entity another query changed", async () => {
    const { dataConnect, socket } = start(memory);
    const { seen, observer } = seeing();
    const stop = dataConnect.query("Movie").subscribe(observer);
    const live = await socket(0, 2);
    const extensions = { dataConnect: [{ path: ["movie"], entityId: "m1" }], ttl: 600 };
    live.reply({ requestId: live.sent[1]?.requestId, data: { movie: { title: "Alien" } }, extensions });
    await until("the first result", () => seen.results.length === 1);
    const other = dataConnect.query("Other").execute({ fetchPolicy: "serverOnly" });
    await socket(0, 3);
    live.reply({ requestId: live.sent[2]?.requestId, data: { movie: { title: "Aliens" } }, extensions });
    await other;
    await until("the change", () => seen.results.length === 2);
    expect(seen.results[1]).toEqual({ movie: { title: "Aliens" } });
    expect(seen.sources).toEqual(["server", "cache"]);
    const late = seeing();
    const stopLate = dataConnect.query("Movie").subscribe(late.observer);
    await until("the cached result", () => late.seen.results.length === 1);
    expect(late.seen.sources).toEqual(["cache"]);
    stopLate();
    stop();
  });

  test("a stored cache is there for the next start", async () => {
    const stored = { cache: { storage: CacheStorage.persistent } };
    const name = "data-connect-stored";
    const config = { connector: "movies", location: "us-west2", service: "nsh" };
    const open = () => {
      const app = initializeApp(demoOptions(), name);
      const dataConnect = getDataConnect(config, app, stored);
      connectDataConnectEmulator(dataConnect, "127.0.0.1", 19399);
      return { app, query: dataConnect.query("List") };
    };
    const first = open();
    await answering(() => [200, { data: { n: 1 } }], () => first.query.execute());
    await deleteApp(first.app);
    expect((await open().query.execute(only)).data).toEqual({ n: 1 });
  });
});

describe("data connect values", () => {
  for (const { text, seconds, nanoseconds, json } of timestamps.valid) {
    test(`the timestamp ${text}`, () => {
      const timestamp = Timestamp.fromJson(text);
      expect([timestamp.seconds, timestamp.nanoseconds, timestamp.toJson()]).toEqual([seconds, nanoseconds, json]);
    });
  }

  for (const text of timestamps.invalid) {
    test(`"${text}" is not a timestamp`, () => {
      expect(() => Timestamp.fromJson(text)).toThrow("data-connect/codec-failed");
    });
  }

  test("a timestamp and a date are the same moment", () => {
    const date = new Date("1969-12-31T23:59:58.250Z");
    expect(Timestamp.fromDate(date).toJson()).toBe("1969-12-31T23:59:58.250000000Z");
    expect(Timestamp.fromDate(date).toDate().getTime()).toBe(date.getTime());
  });

  test("an optional that was never set is left out", () => {
    const optional = new Optional<number>();
    expect([optional.state, JSON.stringify({ optional })]).toEqual(["unset", "{}"]);
    optional.value = null;
    expect([optional.state, JSON.stringify({ optional })]).toEqual(["set", '{"optional":null}']);
    const read = new Optional<Timestamp>((json) => Timestamp.fromJson(json as string), (value) => value.toJson());
    read.fromJson("1970-01-01T00:00:00Z");
    expect([read.value?.seconds, read.toJson()]).toEqual([0, "1970-01-01T00:00:00.000Z"]);
    expect(JSON.stringify(Optional.of(2))).toBe("2");
  });

  test("any value keeps its shape", () => {
    const any = AnyValue.fromJson({ a: [1, Optional.of("x")], at: new Timestamp(0, 0) });
    expect(any.toJson()).toEqual({ a: [1, "x"], at: "1970-01-01T00:00:00.000Z" });
    expect(JSON.stringify(new AnyValue(null))).toBe("null");
  });

  test("native values have a JSON form", () => {
    expect([1, "x", true, 2n ** 60n].map(nativeToJson)).toEqual([1, "x", true, "1152921504606846976"]);
    expect(nativeToJson(new Date(2024, 0, 2))).toBe("2024-01-02");
    expect(() => nativeToJson({})).toThrow("data-connect/codec-failed");
    expect(nativeFromJson("1152921504606846976", "bigint")).toBe(2n ** 60n);
    expect(nativeFromJson("12", "number")).toBe(12);
    expect(nativeFromJson("2024-01-02", "date").getTime()).toBe(Date.UTC(2024, 0, 2));
    for (const [input, type] of [["x", "number"], [1, "string"], [null, "boolean"], ["9".repeat(20), "number"]] as const) {
      expect(() => nativeFromJson(input, type)).toThrow("data-connect/codec-failed");
    }
  });

  test("lists go item by item", () => {
    expect(listSerializer(nativeToJson)([1n, 2n])).toEqual(["1", "2"]);
    expect(listDeserializer((item) => nativeFromJson(item, "bigint"))(["1", "2"])).toEqual([1n, 2n]);
    expect(emptySerializer()).toBe("");
    expect(defaultSerializer(new Timestamp(0, 0))).toBe("1970-01-01T00:00:00.000Z");
  });
});
