import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";
import { contractResults, contractSuite, mapsItsFailure } from "./contract/runner";
import "./core-runtime";

const DB = "http://127.0.0.1:19000";
const ENTRY = "../App.tsx";

contractSuite("core", "./contract/core-app.tsx", { platform: "android" });

test("a product that hides a native failure breaks its contract", async () => {
  const results = await contractResults("./contract/runner-silent-app.tsx");
  expect(results.map(mapsItsFailure)).toEqual([false]);
});

describe("core", () => {
  test("initializes with the demo config", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:init");
    await app.waitFor(
      "text:app same project=demo-nsh db=http://127.0.0.1:19000 storage=demo-nsh.firebasestorage.app",
    );
  });

  test("the pure tier goes through the stubbed network", async () => {
    let hits = 0;
    const app: App = await open(ENTRY, {
      clock: {},
      network: {
        [`GET ${DB}/todos.json`]: () => {
          hits += 1;
          return { status: 200, body: [{ id: 1, title: "one" }] };
        },
      },
    });
    await app.press("id:fetch");
    await app.waitFor(`text:fetch: status=200 body=[{"id":1,"title":"one"}]`);
    expect(hits).toBe(1);
    expect(app.requests().map((r) => `${r.method} ${r.url}`)).toEqual([`GET ${DB}/todos.json`]);
  });

  test("a host call resolves, and failures map to stable codes", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.core.ping": async () => ({ pong: true }),
          "firebase.core.track": () => "tracked",
        },
      },
    });
    await app.press("id:ping");
    await app.waitFor(`text:ping: {"pong":true}`);
    await app.press("id:ping-missing");
    await app.waitFor("text:missing: core/host-error (ERR_NSH_HOST_ERROR)");
    await app.press("id:ping-denied");
    await app.waitFor("text:other: core/access-denied (ERR_ACCESS_DENIED)");
    await app.press("id:post");
    await app.waitFor("text:post: ok");
    expect(app.host.posts()).toEqual([{ name: "firebase.core.track", data: { name: "demo" } }]);
    await app.press("id:post-denied");
    await app.waitFor("text:other-post: core/access-denied (ERR_ACCESS_DENIED)");
    await app.press("id:map-unavailable");
    await app.waitFor(
      "text:core/unavailable (ERR_FEATURE_UNAVAILABLE_ON_PLATFORM): no host answers `firebase.core.ping` in the pure tier; use the product's fetch transport",
    );
  });

  test("a config document loads with the emulator switch winning", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:config");
    await app.waitFor("text:config db=http://127.0.0.1:19000 storage=http://127.0.0.1:19199 project=demo-nsh");
    await app.press("id:config-pure");
    await app.waitFor(
      "text:config db=http://10.9.9.9:17000 storage=https://firebasestorage.googleapis.com/v0/b/demo-nsh.firebasestorage.app/o project=demo-nsh",
    );
  });

  test("an error never holds the query of its URL", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:deny-message");
    await app.waitFor("text:safe");
  });

  test("the event bus fans out and off stops a listener", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:subscribe");
    await app.press("id:emit");
    await app.waitFor("text:a=1 b=1");
    await app.press("id:emit");
    await app.waitFor("text:a=2 b=2");
    await app.press("id:off-b");
    await app.press("id:emit");
    await app.waitFor("text:a=3 b=2");
  });

  test("a refused network capability rejects with ERR_ACCESS_DENIED through the facade", async () => {
    let hits = 0;
    const app: App = await open(ENTRY, {
      clock: {},
      network: {
        [`GET https://denied.example.test/.json?auth=fake-token`]: () => {
          hits += 1;
          return { status: 200, body: "the stub must never answer" };
        },
      },
    });
    await app.press("id:deny");
    await app.waitFor("text:deny: core/access-denied (ERR_ACCESS_DENIED)");
    expect(hits).toBe(0);
  });
});
