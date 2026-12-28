import { describe, expect, open, test } from "nsh/test";
import type { App, OpenOptions } from "nsh/test";

const ENTRY = "./firestore-queue-app.tsx";
const DATABASE = "projects/demo-nsh/databases/(default)";
const ROOT = `http://127.0.0.1:18080/v1/${DATABASE}/documents`;
const COMMIT = `POST ${ROOT}:commit`;
const LOOKUP = `POST ${ROOT}:batchGet`;
const BEGIN = `POST ${ROOT}:beginTransaction`;
const UPDATED = "2026-01-02T03:04:05.000006Z";
const LEGACY = `nsh.firebase.firestore.[DEFAULT].http://127.0.0.1:18080.${DATABASE}`;
const TOKEN_A = "x.eyJzdWIiOiJ1LWEifQ.y";
const TOKEN_B = "x.eyJzdWIiOiJ1LWIifQ.y";

type Routes = NonNullable<OpenOptions["network"]>;

const nameOf = (path: string) => `${DATABASE}/documents/${path}`;
const LOST = { status: 0, body: "", error: "the connection was reset" };
const refused = (code: number, status: string, message = "no") => ({ status: code, body: { error: { code, message, status } } });
const CLOSED = refused(400, "INVALID_ARGUMENT", "Transaction is invalid or closed.");
const counted = (updateTime: string) => ({ body: [{ found: { name: nameOf("ui-n/a"), updateTime } }] });

function inTurn<T>(...replies: T[]): () => T {
  let turn = 0;
  return () => replies[Math.min(turn++, replies.length - 1)]!;
}

async function start(network: Routes, storage?: Record<string, string>): Promise<App> {
  return open(ENTRY, { clock: {}, network, ...(storage ? { storage } : {}) });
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

const saved = JSON.stringify({
  documents: [{ path: "ui-old/a", fields: { n: { integerValue: "7" } }, createTime: UPDATED, updateTime: UPDATED }],
  namedQueries: [],
  bundles: [],
  writes: [[{ update: { name: nameOf("ui-old/b"), fields: {} } }]],
});

describe("firestore write queue", () => {
  test("an offline write is kept and sent when the network returns", async () => {
    const app = await start({ [COMMIT]: inTurn<object>(LOST, refused(503, "UNAVAILABLE", "later"), { body: {} }) });
    await says(app, "offline-write", "ok");
    expect(sent(app, ":commit").length).toBe(3);
  });

  test("writes reach the server in the order they were made", async () => {
    const app = await start({ [COMMIT]: inTurn<object>(LOST, { body: {} }) });
    await says(app, "two-writes", "ok");
    const order = sent(app, ":commit").map(({ writes }) => writes[0].update.fields.n.integerValue);
    expect(order).toEqual(["1", "1", "2"]);
  });

  test("an increment whose reply was lost is not applied twice", async () => {
    const app = await start({
      [COMMIT]: inTurn<object>(LOST, CLOSED),
      [BEGIN]: { body: { transaction: "dDE=" } },
      [LOOKUP]: inTurn(counted(UPDATED), counted("2026-01-02T03:04:06.000000Z")),
    });
    await says(app, "lost-increment", "ok");
    const commits = sent(app, ":commit");
    expect(commits.map(({ transaction }) => transaction)).toEqual(["dDE=", "dDE="]);
  });

  test("an increment that never reached the server is sent again", async () => {
    const app = await start({
      [COMMIT]: inTurn<object>(LOST, CLOSED, { body: {} }),
      [BEGIN]: { body: { transaction: "dDE=" } },
      [LOOKUP]: counted(UPDATED),
    });
    await says(app, "lost-increment", "ok");
    expect(sent(app, ":commit").length).toBe(3);
    expect(sent(app, ":beginTransaction").length).toBe(2);
  });

  test("a saved write is only sent for the user who made it", async () => {
    let otherDone = false;
    const app = await start({
      [COMMIT]: ({ body }) => {
        const forB = (body ?? "").includes("ui-users/for-b");
        otherDone ||= forB;
        return forB || otherDone ? { body: {} } : LOST;
      },
    });
    await says(app, "per-user", "ok");
    const commits = app.requests().filter((request) => request.url.endsWith(":commit"));
    expect(commits.length).toBeGreaterThan(2);
    for (const request of commits) {
      const token = (request.body ?? "").includes("for-a") ? TOKEN_A : TOKEN_B;
      expect(request.headers.authorization).toBe(`Bearer ${token}`);
    }
  });
});

describe("firestore saved cache", () => {
  test("data saved by the previous version is read and its writes sent", async () => {
    const app = await start({ [LOOKUP]: LOST, [COMMIT]: { body: {} } }, { [LEGACY]: saved });
    await says(app, "old-storage", "true 7");
    expect(sent(app, ":commit")[0].writes[0].update.name).toBe(nameOf("ui-old/b"));
    expect(app.storage()[LEGACY]).toBeUndefined();
  });

  test("a listener that cannot reach the server gets the saved document", async () => {
    const app = await start({ [COMMIT]: { body: {} } }, { [LEGACY]: saved });
    await says(app, "listen-offline", "true 7");
  });
});
