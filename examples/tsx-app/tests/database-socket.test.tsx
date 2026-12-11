import { describe, expect, open, test } from "nsh/test";
import { deleteApp, demoOptions, FirebaseError, initializeApp } from "nsh-firebase/core";
import {
  Database,
  type DataSnapshot,
  endAt,
  FirebaseList,
  FirebaseSortedList,
  forceLongPolling,
  get,
  getServerTime,
  goOffline,
  goOnline,
  increment,
  keepSynced,
  limitToLast,
  off,
  onChildAdded,
  onDisconnect,
  onValue,
  orderByChild,
  push,
  query,
  ref,
  refFromURL,
  runTransaction,
  set,
  setPriority,
  setWithPriority,
  startAt,
  update,
} from "nsh-firebase/database";
import { splitFrames } from "../../../tsx/database/link";

const HASH_OF_ONE = "YPVfR2bXt/lcDjiQZ8pOkAd3qkQ=";

class FakeSocket {
  readonly heard: { r: number; a: string; b: Record<string, unknown> }[] = [];
  closed = false;
  private readonly messages: (string | null)[] = [];
  private wake: (() => void) | null = null;

  constructor(readonly url: string) {}

  async read(): Promise<string | null> {
    while (this.messages.length === 0) {
      await new Promise<void>((resolve) => {
        this.wake = resolve;
      });
    }
    return this.messages.shift() ?? null;
  }

  async write(text: string): Promise<void> {
    this.heard.push(JSON.parse(text).d);
  }

  async close(): Promise<void> {
    this.closed = true;
    this.vanish();
  }

  vanish(): void {
    this.push(null);
  }

  say(message: unknown): void {
    this.push(JSON.stringify(message));
  }

  shake(ts = Date.now()): void {
    this.say({ t: "c", d: { t: "h", d: { ts, v: "5", h: "127.0.0.1:19000", s: "s" } } });
  }

  answer(r: number, s = "ok", d: unknown = {}): void {
    this.say({ t: "d", d: { r, b: { s, d } } });
  }

  data(p: string, d: unknown): void {
    this.say({ t: "d", d: { a: "d", b: { p, d } } });
  }

  private push(message: string | null): void {
    this.messages.push(message);
    this.wake?.();
  }
}

async function until(met: () => boolean, what: string): Promise<void> {
  for (let tries = 0; tries < 400; tries++) {
    if (met()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(`never happened: ${what}`);
}

const idle = () => new Promise((resolve) => setTimeout(resolve, 30));

let apps = 0;

function start() {
  const app = initializeApp(demoOptions(), `database-socket-${++apps}`);
  const sockets: FakeSocket[] = [];
  const db = new Database(app, {
    openSocket: async (url) => {
      const socket = new FakeSocket(url);
      sockets.push(socket);
      return socket;
    },
  });
  const connected = async (count = 1): Promise<FakeSocket> => {
    await until(() => sockets.length >= count, `socket ${count}`);
    const socket = sockets[count - 1];
    socket.shake();
    await idle();
    return socket;
  };
  return { app, db, sockets, connected, todo: ref(db, "todo") };
}

async function codeOf(work: () => unknown): Promise<string> {
  try {
    await work();
    return "ok";
  } catch (error) {
    return (error as FirebaseError).code;
  }
}

const vals = (into: unknown[]) => (snapshot: DataSnapshot) => {
  into.push(snapshot.val());
};

describe("the database over its socket", () => {
  test("a listener opens one socket and hears each change", async () => {
    const { todo, sockets, connected } = start();
    const seen: unknown[] = [];
    onValue(todo, vals(seen));
    const socket = await connected();
    expect(socket.url).toBe("ws://127.0.0.1:19000/.ws?v=5");
    expect(socket.heard).toEqual([{ r: 1, a: "q", b: { p: "/todo", h: "" } }]);
    socket.data("todo", { a: 1 });
    socket.answer(1);
    socket.data("todo/a", 2);
    await until(() => seen.length === 2, "two values");
    expect(seen).toEqual([{ a: 1 }, { a: 2 }]);
    off(todo);
    await idle();
    expect(socket.heard[1]).toEqual({ r: 2, a: "n", b: { p: "/todo" } });
    socket.data("todo/a", 3);
    await idle();
    expect(seen.length).toBe(2);
    expect(sockets.length).toBe(1);
  });

  test("a dropped socket is opened again and the listener with it", async () => {
    const { todo, connected } = start();
    const seen: unknown[] = [];
    onValue(todo, vals(seen));
    const first = await connected();
    first.data("todo", 1);
    first.answer(1);
    await until(() => seen.length === 1, "a value");
    first.vanish();
    const second = await connected(2);
    expect(second.heard).toEqual([{ r: 2, a: "q", b: { p: "/todo", h: HASH_OF_ONE } }]);
  });

  test("a refused listener hears why once", async () => {
    const { todo, connected } = start();
    const codes: string[] = [];
    onValue(todo, () => {}, (error) => codes.push(error.code));
    const socket = await connected();
    socket.answer(1, "permission_denied", "Permission denied");
    await until(() => codes.length > 0, "the refusal");
    expect(codes).toEqual(["database/permission-denied"]);
  });

  test("a write made offline shows at once and lands after the connection", async () => {
    const { db, todo, sockets, connected } = start();
    goOffline(db);
    const seen: unknown[] = [];
    onValue(todo, vals(seen));
    const written = set(todo, { a: 1 });
    await until(() => seen.length === 1, "the local value");
    expect(seen).toEqual([{ a: 1 }]);
    expect(sockets.length).toBe(0);
    goOnline(db);
    const socket = await connected();
    expect(socket.heard.map(({ a }) => a)).toEqual(["q", "p"]);
    socket.answer(1);
    socket.answer(2);
    await written;
  });

  test("writes send what the protocol names", async () => {
    const { todo, connected } = start();
    const merged = update(todo, { b: 2 });
    const socket = await connected();
    const refused = codeOf(() => setWithPriority(todo, "x", 3));
    await idle();
    const left = onDisconnect(todo).set("gone");
    await idle();
    expect(socket.heard).toEqual([
      { r: 1, a: "m", b: { p: "/todo", d: { b: 2 } } },
      { r: 2, a: "p", b: { p: "/todo", d: { ".value": "x", ".priority": 3 } } },
      { r: 3, a: "o", b: { p: "/todo", d: "gone" } },
    ]);
    socket.answer(1);
    socket.answer(2, "permission_denied");
    socket.answer(3);
    await merged;
    expect(await refused).toBe("database/permission-denied");
    await left;
  });

  test("a bad path or value fails before the network", async () => {
    const { todo, sockets } = start();
    const bad = [
      () => set(todo.child("a.b"), 1),
      () => set(todo, { "x/y": 1 }),
      () => set(todo, { a: () => 1 }),
      () => setPriority(todo, true as never),
      () => increment(Number.NaN),
      () => update(todo, { a: 1, "a/b": 2 }),
    ];
    for (const work of bad) expect(await codeOf(work)).toBe("database/invalid-argument");
    expect(await codeOf(forceLongPolling)).toBe("core/unavailable");
    expect(sockets.length).toBe(0);
  });

  test("a transaction runs on the value the server has", async () => {
    const { todo, connected } = start();
    const counted = runTransaction(todo, (count: number | null) => (count ?? 0) + 1);
    const socket = await connected();
    socket.data("todo", 5);
    socket.answer(1);
    socket.answer(2, "datastale");
    await idle();
    socket.data("todo", 6);
    socket.answer(3);
    const { committed, snapshot } = await counted;
    expect([committed, snapshot.val()]).toEqual([true, 6]);
  });

  test("a push has its key before the server answers", async () => {
    const { todo, connected } = start();
    const pushed = push(todo, 1);
    expect(pushed.key!.length).toBe(20);
    const socket = await connected();
    expect(socket.heard[0].b.p).toBe(`/todo/${pushed.key}`);
    socket.answer(1);
    expect((await pushed).key).toBe(pushed.key);
  });

  test("a token goes over the socket and never in its url", async () => {
    const { db, connected } = start();
    db.setAuthToken("token-1");
    const written = db.ref("todo").set(1);
    const socket = await connected();
    expect(socket.url).not.toContain("token");
    expect(socket.heard).toEqual([
      { r: 1, a: "auth", b: { cred: "token-1" } },
      { r: 2, a: "p", b: { p: "/todo", d: 1 } },
    ]);
    socket.answer(1);
    socket.answer(2);
    await written;
  });

  test("a child listener can end after one event", async () => {
    const { todo, connected } = start();
    const keys: unknown[] = [];
    onChildAdded(todo, (snapshot) => keys.push(snapshot.key), { onlyOnce: true });
    const socket = await connected();
    socket.data("todo", { a: 1, b: 2 });
    socket.answer(1);
    await idle();
    expect(keys).toEqual(["a"]);
  });

  test("a kept place is listened to until it is let go", async () => {
    const { todo, connected } = start();
    await keepSynced(todo, true);
    off(todo);
    const socket = await connected();
    expect(socket.heard.map(({ a }) => a)).toEqual(["q"]);
    await keepSynced(todo, false);
    await idle();
    expect(socket.heard.map(({ a }) => a)).toEqual(["q", "n"]);
  });

  test("the server time follows the handshake", async () => {
    const { db, sockets } = start();
    getServerTime(db);
    await until(() => sockets.length === 1, "a socket");
    sockets[0].shake(Date.now() + 3_600_000);
    await idle();
    expect(getServerTime(db).getTime()).toBeGreaterThan(Date.now() + 3_500_000);
  });

  test("a list follows the order of its query", async () => {
    const { todo, connected } = start();
    const steps: string[] = [];
    const list = new FirebaseList({
      query: query(todo, orderByChild("n")),
      onChildAdded: (index, child) => steps.push(`+${index} ${child.key}`),
      onChildRemoved: (index, child) => steps.push(`-${index} ${child.key}`),
      onChildMoved: (from, to) => steps.push(`${from}>${to}`),
    });
    const socket = await connected();
    socket.data("todo", { a: { n: 1 }, b: { n: 2 } });
    socket.answer(1);
    socket.data("todo/a/n", 3);
    socket.data("todo/b", null);
    await idle();
    expect(steps).toEqual(["+0 a", "+1 b", "0>1", "-0 b"]);
    expect(list.snapshots.map(({ key }) => key)).toEqual(["a"]);
    list.clear();
  });

  test("a sorted list follows its comparator", async () => {
    const { todo, connected } = start();
    const list = new FirebaseSortedList({ query: todo, comparator: (a, b) => (a.key! < b.key! ? 1 : -1) });
    const socket = await connected();
    socket.data("todo", { a: 1, b: 2 });
    socket.answer(1);
    await idle();
    expect(list.snapshots.map(({ key }) => key)).toEqual(["b", "a"]);
  });

  test("a deleted app ends its listeners and its socket", async () => {
    const { app, db, todo, sockets, connected } = start();
    const codes: string[] = [];
    onValue(todo, () => {}, (error) => codes.push(error.code));
    const socket = await connected();
    await deleteApp(app);
    await idle();
    expect(codes).toEqual(["core/app-deleted"]);
    expect(socket.closed).toBe(true);
    expect(await codeOf(() => get(ref(db, "a")))).toBe("core/app-deleted");
    expect(sockets.length).toBe(1);
  });

  test("a socket the app may not open fails each call", async () => {
    const app = initializeApp(demoOptions(), "database-socket-refused");
    const db = new Database(app, {
      openSocket: async () => {
        throw new FirebaseError("core/access-denied", "127.0.0.1 is not granted");
      },
    });
    expect(await codeOf(() => get(ref(db, "a")))).toBe("core/access-denied");
  });

  test("a callback that throws does not stop the others", async () => {
    const { todo, connected } = start();
    const seen: unknown[] = [];
    onValue(todo, () => {
      throw new Error("the app's callback failed");
    });
    onValue(todo, vals(seen));
    const socket = await connected();
    socket.data("todo", 1);
    await until(() => seen.length === 1, "a value");
  });

  test("references and queries are checked where they are made", async () => {
    const { db } = start();
    const place = refFromURL(db, "http://127.0.0.1:19000/a%20b/c?x=1");
    expect(place.path).toBe("a b/c");
    expect(String(place)).toBe("http://127.0.0.1:19000/a%20b/c");
    expect(place.parent?.key).toBe("a b");
    expect(place.root.key).toBe(null);
    const bad = [
      () => refFromURL(db, "https://other.test/a"),
      () => query(place, orderByChild("n"), orderByChild("m")),
      () => query(place, limitToLast(0)),
    ];
    for (const work of bad) expect(await codeOf(work)).not.toBe("ok");
    expect(await codeOf(() => query(place, orderByChild("n"), startAt(1), endAt(2, "k")))).toBe("ok");
  });

  test("a long message is counted and split between characters", () => {
    const text = "\u{1f600}".repeat(16_384);
    const [count, ...parts] = splitFrames(text);
    expect(count).toBe(String(parts.length));
    expect(parts.every((part) => part.length <= 16_384)).toBe(true);
    expect(parts.join("")).toBe(text);
    expect(splitFrames("short")).toEqual(["short"]);
  });
});

describe("the database on disk", () => {
  const openOffline = (storage?: Record<string, string>) =>
    open("./database-disk-app.tsx", { clock: {}, network: {}, ...(storage ? { storage } : {}) });

  test("what was written offline is there when the app opens again", async () => {
    const first = await openOffline();
    await first.press("id:write");
    await first.waitFor('text:value: {"a":1}');
    await first.clock!.runFor(1_000);
    const saved = (await first.storage()) as Record<string, string>;
    const keys = Object.keys(saved).filter((key) => key.startsWith("nsh.firebase.database."));
    expect(keys.length).toBe(1);
    const second = await openOffline(saved);
    await second.press("id:read");
    await second.waitFor('text:value: {"a":1}');
  });

  test("nothing is kept once persistence is turned off", async () => {
    const app = await openOffline();
    await app.press("id:write");
    await app.waitFor('text:value: {"a":1}');
    await app.clock!.runFor(1_000);
    await app.press("id:forget");
    await app.waitFor("text:value: forgotten");
    const saved = (await app.storage()) as Record<string, string>;
    expect(Object.keys(saved).filter((key) => key.startsWith("nsh.firebase.database."))).toEqual([]);
  });
});
