import { describe, expect, open, test } from "nsh/test";
import type { App, OpenOptions } from "nsh/test";
import { Bytes, GeoPoint, Timestamp, VectorValue } from "nsh-firebase/firestore";

const ENTRY = "./firestore-app.tsx";
const DATABASE = "projects/demo-nsh/databases/(default)";
const ROOT = `http://127.0.0.1:18080/v1/${DATABASE}/documents`;
const COMMIT = `POST ${ROOT}:commit`;
const LOOKUP = `POST ${ROOT}:batchGet`;
const QUERY = `POST ${ROOT}:runQuery`;
const BEGIN = `POST ${ROOT}:beginTransaction`;
const UPDATED = "2026-01-02T03:04:05.000006Z";

type Routes = NonNullable<OpenOptions["network"]>;

const nameOf = (path: string) => `${DATABASE}/documents/${path}`;
const string = (value: string) => ({ stringValue: value });
const integer = (value: number) => ({ integerValue: String(value) });
const found = (path: string, fields: object, updateTime = UPDATED) => ({
  found: { name: nameOf(path), fields, createTime: UPDATED, updateTime },
});
const LA = found("ui-cities/LA", { pop: integer(4), at: { mapValue: { fields: { name: string("LA") } } } });
const refused = (code: number, status: string, message = "no") => ({ status: code, body: { error: { code, message, status } } });
const row = (path: string, fields: object) => ({ document: { name: nameOf(path), fields } });

async function start(network: Routes): Promise<App> {
  return open(ENTRY, { clock: {}, network });
}

async function says(app: App, name: string, line: string): Promise<void> {
  await app.press(`id:${name}`);
  await app.waitFor(`text:${name}: ${line}`);
}

function sent(app: App, verb: string): any[] {
  return app
    .requests()
    .filter((request) => request.url.endsWith(verb))
    .map((request) => JSON.parse(request.body ?? "null"));
}

describe("firestore by path", () => {
  test("setDoc commits the typed fields", async () => {
    const app = await start({ [COMMIT]: { body: {} } });
    await says(app, "set", "ok");
    expect(app.requests()[0]?.headers["content-type"]).toBe("application/json");
    expect(sent(app, ":commit")).toEqual([
      {
        writes: [
          {
            update: {
              name: nameOf("ui-todos/one"),
              fields: {
                done: { booleanValue: false },
                title: string("one"),
                count: integer(3),
                price: { doubleValue: 1.5 },
                tags: { arrayValue: { values: [string("a"), integer(2)] } },
                meta: {
                  mapValue: {
                    fields: { deep: { doubleValue: 1.5 }, ok: { booleanValue: true }, note: { nullValue: "NULL_VALUE" } },
                  },
                },
              },
            },
          },
        ],
      },
    ]);
  });

  test("setDoc with merge masks the leaves, and an empty merge is sent", async () => {
    const app = await start({ [COMMIT]: { body: {} } });
    await says(app, "merge", "ok");
    await says(app, "merge-empty", "ok");
    const masks = sent(app, ":commit").map(({ writes }) => writes[0].updateMask);
    expect(masks).toEqual([{ fieldPaths: ["title", "meta.deep"] }, { fieldPaths: [] }]);
  });

  test("getDoc reads a document, and a missing one exists not", async () => {
    const app = await start({
      [`GET ${ROOT}/ui-todos/one`]: { body: { name: nameOf("ui-todos/one"), fields: { title: string("one"), count: integer(3) } } },
      [`GET ${ROOT}/ui-nowhere/none`]: refused(404, "NOT_FOUND", "Document not found."),
      [`GET ${ROOT}/ui-lost/x`]: refused(404, "NOT_FOUND", "The database (default) does not exist for project demo-nsh"),
    });
    await says(app, "get", 'exists=true data={"title":"one","count":3}');
    await says(app, "missing", "exists=false data=none");
    await app.press("id:no-database");
    await app.waitFor("text:/^no-database: firestore\\/not-found/");
  });

  test("addDoc commits under an id of its own, which must be new", async () => {
    const app = await start({ [COMMIT]: { body: {} } });
    await app.press("id:add");
    await app.waitFor("text:/^add: [A-Za-z0-9]{20}$/");
    const [write] = sent(app, ":commit")[0].writes;
    expect(write.update.name).toMatch(/ui-todos\/[A-Za-z0-9]{20}$/);
    expect(write.currentDocument).toEqual({ exists: false });
  });

  test("deleteDoc commits a delete", async () => {
    const app = await start({ [COMMIT]: { body: {} } });
    await says(app, "delete", "ok");
    expect(sent(app, ":commit")).toEqual([{ writes: [{ delete: nameOf("ui-todos/one") }] }]);
  });

  test("runQuery posts the structured query", async () => {
    const app = await start({
      [QUERY]: { body: [row("ui-cities/A", {}), row("ui-cities/B", {}), { readTime: UPDATED }] },
    });
    await says(app, "query", "A B");
    await says(app, "query-plain", "2 docs");
    expect(sent(app, ":runQuery")).toEqual([
      {
        structuredQuery: {
          from: [{ collectionId: "ui-cities" }],
          where: { fieldFilter: { field: { fieldPath: "state" }, op: "EQUAL", value: string("CA") } },
          orderBy: [{ field: { fieldPath: "pop" }, direction: "DESCENDING" }],
          limit: 2,
        },
      },
      { structuredQuery: { from: [{ collectionId: "ui-cities" }], limit: 5 } },
    ]);
  });

  test("a denied read keeps the server's code", async () => {
    const app = await start({
      [`GET ${ROOT}/ui-denied/x`]: refused(403, "PERMISSION_DENIED", "Missing or insufficient permissions."),
    });
    await app.press("id:denied");
    await app.waitFor(
      "text:/^denied: firestore\\/permission-denied: Missing or insufficient permissions. \\(403\\)$/",
    );
  });

  test("a body that is not JSON is an invalid response", async () => {
    const app = await start({ [`GET ${ROOT}/ui-badjson/x`]: { body: "not-json" } });
    await says(app, "bad-json", "firestore/invalid-response: the server sent a body that is not JSON");
  });

  test("bad arguments are refused before any request", async () => {
    const app = await start({});
    await says(
      app,
      "bad-path",
      "core/invalid-argument: not a document path: `ui-todos` must name collection/document pairs (an even segment count)",
    );
    await says(app, "query-in", "core/invalid-argument: `in` needs an array value");
    await says(
      app,
      "query-bad-op",
      "core/invalid-argument: %%% is not a where op; one of ==, <, <=, >, >=, !=, array-contains, in, not-in, array-contains-any",
    );
    await app.press("id:undefined");
    await app.waitFor("text:/^undefined: (core|firestore)\\/invalid-/");
    await app.press("id:bad-settings");
    await app.waitFor("text:/^bad-settings: core\\/invalid-argument: cacheSizeBytes/");
    expect(app.requests().length).toBe(0);
  });

  test("a host with native modules is never called", async () => {
    const app = await open(ENTRY, { clock: {}, network: { [COMMIT]: { body: {} } }, host: { handlers: {} } });
    await says(app, "set", "ok");
    expect(app.host.calls().filter(({ name }) => name.startsWith("firebase.firestore"))).toEqual([]);
  });
});

describe("firestore tokens", () => {
  const AUTH = `GET ${ROOT}/ui-auth/a`;

  test("a token set by hand rides as the bearer", async () => {
    const app = await start({ [AUTH]: { body: { name: nameOf("ui-auth/a"), fields: { ok: { booleanValue: true } } } } });
    await says(app, "auth", 'exists=true data={"ok":true}');
    expect(app.requests()[0]?.headers.authorization).toBe("Bearer tok-1");
  });

  test("a refused token of the app is renewed once", async () => {
    const app = await start({
      [AUTH]: ({ headers }) =>
        headers.authorization === "Bearer fresh"
          ? { body: { name: nameOf("ui-auth/a"), fields: {} } }
          : refused(401, "UNAUTHENTICATED"),
    });
    await says(app, "auth-provider", "exists=true data={}");
    const headers = app.requests().map((request) => [request.headers.authorization, request.headers["x-firebase-appcheck"]]);
    expect(headers).toEqual([
      ["Bearer stale", "checked"],
      ["Bearer fresh", "checked"],
    ]);
  });
});

describe("firestore references and snapshots", () => {
  test("a document of every type decodes to its classes", async () => {
    const app = await start({
      [LOOKUP]: {
        body: [
          found("ui-typed/x", {
            when: { timestampValue: "2026-01-01T00:00:00Z" },
            bytes: { bytesValue: "AQI=" },
            where: { geoPointValue: { latitude: 1.5, longitude: 2 } },
            vector: { mapValue: { fields: { __type__: string("__vector__"), value: { arrayValue: { values: [{ doubleValue: 0.5 }] } } } } },
            reference: { referenceValue: nameOf("a/b") },
            list: { arrayValue: { values: [{ nullValue: "NULL_VALUE" }, { doubleValue: "NaN" }] } },
          }),
        ],
      },
    });
    await says(
      app,
      "typed",
      "when:Timestamp bytes:Bytes where:GeoPoint vector:VectorValue reference:DocumentReference list:[null,number] 2026-01-01T00:00:00.000Z 1,2 1.5 0.5 a/b",
    );
  });

  test("a type the client does not know is invalid data", async () => {
    const app = await start({ [LOOKUP]: { body: [found("ui-typed/x", { odd: { colorValue: "red" } })] } });
    await app.press("id:bad-type");
    await app.waitFor("text:/^bad-type: firestore\\/invalid-data/");
  });

  test("a snapshot knows its document", async () => {
    const app = await start({ [LOOKUP]: { body: [LA] } });
    await says(app, "snapshot", "LA ui-cities/LA true LA  6000 false true true ui-cities  LA");
    expect(sent(app, ":batchGet")[0]).toEqual({ documents: [nameOf("ui-cities/LA")] });
  });

  test("a document that is missing has no data", async () => {
    const app = await start({ [LOOKUP]: { body: [{ missing: nameOf("ui-cities/Atlantis"), readTime: UPDATED }] } });
    await says(app, "absent", "false undefined");
  });

  test("an answer about another document is an invalid response", async () => {
    const app = await start({ [LOOKUP]: { body: [LA] } });
    await app.press("id:absent");
    await app.waitFor("text:/^absent: firestore\\/invalid-response/");
  });

  test("a named database, a production project and settings choose the url", async () => {
    const elsewhere = { body: [{ missing: "projects/other-nsh/databases/eu data/documents/c/d" }] };
    const configured = { body: [{ missing: "projects/other-nsh/databases/settings/documents/c/d" }] };
    const app = await start({
      "POST http://127.0.0.1:18081/v1/projects/other-nsh/databases/eu%20data/documents:batchGet": elsewhere,
      "POST http://127.0.0.1:18082/v1/projects/other-nsh/databases/settings/documents:batchGet": configured,
    });
    await says(app, "named-database", "https://firestore.googleapis.com false");
    await says(app, "settings", "false");
  });

  test("values know their range and their JSON", () => {
    expect(() => new GeoPoint(91, 0)).toThrow("latitude");
    expect(() => new Timestamp(0, -1)).toThrow("nanoseconds");
    expect(Timestamp.fromMillis(-1).toMillis()).toBe(-1);
    expect(new Timestamp(1, 0) < new Timestamp(1, 5)).toBe(true);
    const time = new Timestamp(5, 6);
    expect(Timestamp.fromJSON(time.toJSON()).isEqual(time)).toBe(true);
    expect(GeoPoint.fromJSON(new GeoPoint(1, 2).toJSON()).isEqual(new GeoPoint(1, 2))).toBe(true);
    expect(Bytes.fromJSON(Bytes.fromBase64String("AQI=").toJSON()).toBase64()).toBe("AQI=");
    expect(VectorValue.fromJSON(new VectorValue([1, 2]).toJSON()).toArray()).toEqual([1, 2]);
  });
});

describe("firestore writes", () => {
  test("not a number and ignored undefined values are written", async () => {
    const lenient = ROOT.replace("(default)", "lenient");
    const app = await start({ [COMMIT]: { body: {} }, [`POST ${lenient}:commit`]: { body: {} } });
    await says(app, "nan", "ok");
    await app.press("id:ignore-undefined");
    await app.waitFor("text:/^ignore-undefined: /");
    const [first] = sent(app, ":commit");
    expect(first.writes[0].update.fields).toEqual({ n: { doubleValue: "NaN" } });
  });

  test("updateDoc takes fields and values in turn", async () => {
    const app = await start({ [COMMIT]: { body: {} } });
    await says(app, "update", "ok");
    expect(sent(app, ":commit")[0].writes).toEqual([
      {
        update: { name: nameOf("ui-cities/LA"), fields: { at: { mapValue: { fields: { name: string("x") } } } } },
        updateMask: { fieldPaths: ["at.name"] },
        updateTransforms: [{ fieldPath: "seen", setToServerValue: "REQUEST_TIME" }],
        currentDocument: { exists: true },
      },
    ]);
  });

  test("a batch is one commit, once", async () => {
    const app = await start({
      [BEGIN]: { body: { transaction: "dDE=" } },
      [LOOKUP]: { body: [found("ui-cities/B", { n: integer(1) })] },
      [COMMIT]: { body: {} },
    });
    await says(app, "batch", "ok");
    const commits = sent(app, ":commit");
    expect(commits.length).toBe(1);
    expect(commits[0].transaction).toBe("dDE=");
    expect(sent(app, ":batchGet")).toEqual([{ documents: [nameOf("ui-cities/B")] }]);
    expect(commits[0].writes.map((write: any) => write.delete ?? write.update.name)).toEqual(
      ["A", "B", "C"].map((id) => nameOf(`ui-cities/${id}`)),
    );
    await says(app, "batch-twice", "firestore/failed-precondition: the batch was already committed");
    await app.press("id:batch-foreign");
    await app.waitFor("text:/^batch-foreign: core\\/invalid-argument/");
  });

  test("a terminated instance refuses, and the next one is new", async () => {
    const app = await start({});
    await says(app, "terminated", "true firestore/failed-precondition");
  });
});

describe("firestore queries", () => {
  test("limitToLast gives the documents in the order asked for", async () => {
    const app = await start({ [QUERY]: { body: [row("ui-cities/B", {}), row("ui-cities/A", {})] } });
    await says(app, "last-cities", "ui-cities/A ui-cities/B 2 false added:-1:0 added:-1:1 true false");
  });

  test("a converter makes the models and takes them", async () => {
    const app = await start({
      [QUERY]: { body: [row("ui-cities/A", { name: string("Ay"), pop: integer(1) })] },
      [COMMIT]: { body: {} },
    });
    await says(app, "converted", "Ay true 20 ui-cities");
    expect(sent(app, ":commit")[0].writes[0].update.fields).toEqual({ name: string("New"), pop: integer(7) });
  });

  test("aggregates ask for each field once and keep their names", async () => {
    const app = await start({
      [`POST ${ROOT}/ui-cities/LA:runAggregationQuery`]: {
        body: [{ result: { aggregateFields: { a0: integer(9), a1: { nullValue: "NULL_VALUE" }, a2: integer(2) } } }],
      },
      [`POST ${ROOT}:runAggregationQuery`]: { body: [{ result: { aggregateFields: { a0: integer(3) } } }] },
    });
    await says(app, "aggregate", '{"people":9,"mean":null,"many":2}');
    await says(app, "count", "3");
    expect(sent(app, ":runAggregationQuery")[0]).toEqual({
      structuredAggregationQuery: {
        structuredQuery: { from: [{ collectionId: "parts" }] },
        aggregations: [
          { alias: "a0", sum: { field: { fieldPath: "pop" } } },
          { alias: "a1", avg: { field: { fieldPath: "pop" } } },
          { alias: "a2", count: {} },
        ],
      },
    });
  });
});

describe("firestore transactions", () => {
  test("a commit that lost the race runs the update again", async () => {
    let reads = 0;
    let commits = 0;
    const app = await start({
      [LOOKUP]: () => ({ body: [found("ui-cities/LA", { pop: integer(++reads) }, `2026-01-02T03:04:0${reads}Z`)] }),
      [COMMIT]: () => (++commits === 1 ? refused(409, "ABORTED") : { body: {} }),
    });
    await app.press("id:transaction");
    await app.clock!.runFor(2000);
    await app.waitFor("text:transaction: 2 after 2");
    expect(sent(app, ":commit").map(({ writes }) => writes[0].currentDocument)).toEqual([
      { updateTime: "2026-01-02T03:04:01Z" },
      { updateTime: "2026-01-02T03:04:02Z" },
    ]);
  });

  test("a code that cannot be retried ends the transaction", async () => {
    const app = await start({ [LOOKUP]: { body: [LA] }, [COMMIT]: refused(403, "PERMISSION_DENIED") });
    await says(app, "transaction", "firestore/permission-denied: no (403)");
    expect(sent(app, ":commit").length).toBe(1);
  });

  test("the attempts are counted", async () => {
    const app = await start({ [COMMIT]: refused(409, "ABORTED") });
    await says(app, "transaction-once", "firestore/aborted: no (409)");
    expect(sent(app, ":commit").length).toBe(1);
  });

  test("an error of the app's own ends the transaction", async () => {
    const app = await start({});
    await says(app, "transaction-throws", "mine");
    expect(app.requests().length).toBe(0);
  });

  test("a read after a write is refused", async () => {
    const app = await start({});
    await says(
      app,
      "transaction-order",
      "core/invalid-argument: a transaction reads every document before it writes the first",
    );
  });

  test("the timeout ends a transaction that hangs", async () => {
    const app = await start({});
    await app.press("id:transaction-slow");
    await app.clock!.runFor(2100);
    await app.waitFor("text:transaction-slow: firestore/deadline-exceeded: the transaction took more than 2000 ms");
  });

  test("a transaction that timed out does not run again", async () => {
    const app = await start({});
    await app.press("id:transaction-late");
    await app.clock!.runFor(5000);
    await app.waitFor("text:transaction-late: firestore/deadline-exceeded 1");
  });
});
