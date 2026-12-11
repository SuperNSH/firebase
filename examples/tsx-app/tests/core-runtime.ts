import { describe, expect, open, test, type OpenOptions } from "nsh/test";

const ENTRY = "./core-runtime-app.tsx";

async function run(scenario: string, options: OpenOptions = {}): Promise<unknown> {
  const app = await open(ENTRY, { clock: {}, ...options, host: { ...options.host, params: { scenario } } });
  await app.waitUntil(() => !app.texts().includes("running"), { timeout: 20_000 });
  return JSON.parse(app.texts().join(""));
}

const listing = (products: string[]) => ({
  protocol: 2,
  platform: "ios",
  sdkVersion: "13.1.1",
  products,
  features: [],
  configured: true,
});

describe("the native tier", () => {
  test("without a module every native call is unavailable and nothing throws", async () => {
    expect(await run("never")).toEqual(["core/unavailable", false]);
  });

  test("a module given late answers the next call", async () => {
    expect(await run("late")).toEqual(["core/unavailable", 'ok {"token":"module"}']);
  });

  test("a second module replaces the first, events included", async () => {
    expect(await run("twice")).toEqual(['ok {"token":"second"}', ["second"], 0]);
  });

  test("a module that fails to load is not used", async () => {
    expect(await run("broken")).toBe("core/unavailable");
  });

  test("a 0.2.0 host still answers, and what it does not handle runs pure", async () => {
    const handlers = {
      "firebase.messaging.token": async () => ({ token: "host" }),
      "firebase.messaging.deleteToken": async () => {
        throw new Error("boom");
      },
      "firebase.installations.getId": async () => ({ id: "fid" }),
    };
    expect(await run("legacy", { host: { handlers } })).toEqual([
      'ok {"token":"host"}',
      "core/host-error",
      'ok {"id":"fid"}',
      'ok "pure"',
    ]);
  });

  test("a host that lists its products gets only their calls", async () => {
    const handlers = {
      "firebase.core.capabilities": async () => listing(["installations"]),
      "firebase.messaging.token": async () => ({ token: "host" }),
      "firebase.installations.getId": async () => ({ id: "fid" }),
      "firebase.installations.getToken": async () => {
        throw new Error('nshfb2:{"code":"installations/request-failed","message":"offline"}');
      },
    };
    expect(await run("listed", { host: { handlers } })).toEqual([
      "core/unavailable",
      'ok {"id":"fid"}',
      "installations/request-failed",
      'ok "pure"',
    ]);
  });

  test("a host that ignores the probe costs one second, then the pure tier", async () => {
    const handlers = {
      "firebase.core.capabilities": async () => {
        await new Promise((resolve) => setTimeout(resolve, 2500));
        return listing(["messaging"]);
      },
      "firebase.messaging.token": async () => ({ token: "host" }),
    };
    expect(await run("silent", { host: { handlers }, clock: undefined })).toEqual(["core/unavailable", true, true]);
  });

  test("the newest hundred early events replay once, to the first listener", async () => {
    expect(await run("queue")).toEqual([101, "5", "live", ["live"]]);
  });

  test("a listener that throws never silences another", async () => {
    expect(await run("thrower")).toEqual(["one"]);
  });

  test("a call that is never answered times out once, and a late reply is ignored", async () => {
    expect(await run("deadline")).toBe("core/timeout");
  });

  test("an aborted call is cancelled", async () => {
    expect(await run("cancel")).toEqual(["core/cancelled", "core/cancelled"]);
  });

  test("a wrong reply is a host error and a coded failure keeps its code", async () => {
    expect(await run("reply")).toEqual(["core/host-error", "messaging/token-failed"]);
  });

  test("the app's options reach the module before its first call", async () => {
    expect(await run("configure")).toEqual([
      {
        name: "firebase.core.configure",
        args: {
          options: {
            apiKey: "demo-nsh-fake-api-key",
            appId: "1:000000000000:web:demo-nsh",
            projectId: "demo-nsh",
            messagingSenderId: "000000000000",
            storageBucket: "demo-nsh.firebasestorage.app",
            databaseURL: "http://127.0.0.1:19000",
          },
        },
      },
      { name: "firebase.core.setAutomaticDataCollectionEnabled", args: { enabled: false } },
      { name: "firebase.messaging.token", args: {} },
    ]);
  });
});

describe("the app", () => {
  test("a name has one app, and deleting it frees the name", async () => {
    expect(await run("app")).toEqual([true, "core/duplicate-app", 1, 0, ["kept"], "core/app-deleted", false]);
  });

  test("tokens come from one refresh in flight", async () => {
    expect(await run("tokens")).toEqual([
      null,
      ["token-1-true", "token-1-true", "token-1-true"],
      "token-2-false",
      ["a"],
      ["check-1-true", "check-2-true"],
    ]);
  });

  test("request headers carry tokens and what a restricted key needs", async () => {
    const [bare, android, ios] = (await run("headers")) as [boolean, Record<string, string>, Record<string, string>];
    expect(bare).toBe(true);
    expect(android["X-Android-Package"]).toBe("dev.nsh.demo");
    expect(android["X-Android-Cert"]).toBe("00");
    expect(android.Authorization).toBe("Bearer id-token");
    expect("X-Firebase-AppCheck" in android).toBe(false);
    expect(ios["X-Ios-Bundle-Identifier"]).toBe("dev.nsh.demo");
    expect(ios.Authorization).toBe("Firebase id-token");
    expect(ios["X-Firebase-AppCheck"]).toBe("check");
  });

  test("no error or log entry holds a key or a token", async () => {
    expect(await run("secrets")).toEqual(["core/access-denied", false, false]);
  });

  test("requests time out and cancel with a code", async () => {
    const network = {
      "GET http://127.0.0.1:19000/slow": { status: 200, body: "late", delay: 5000 },
      "GET http://127.0.0.1:19000/fast": { status: 200, body: "now" },
    };
    expect(await run("requests", { network })).toEqual(["core/timeout", "core/cancelled", 200]);
  });

  test("production services need no URL in the options", async () => {
    expect(await run("endpoints")).toEqual([
      "https://identitytoolkit.googleapis.com",
      "https://securetoken.googleapis.com",
      "https://demo-nsh-default-rtdb.firebaseio.com",
      "https://europe-west1-demo-nsh.cloudfunctions.net",
      "http://127.0.0.1:19099/identitytoolkit.googleapis.com",
      "http://127.0.0.1:15001/demo-nsh/us-central1",
      "http://127.0.0.1:1/securetoken.googleapis.com",
    ]);
  });

  test("an Android app reaches the emulators on the developer's machine", async () => {
    const urls = (await run("endpoints", { platform: "android" })) as string[];
    expect(urls[4]).toBe("http://10.0.2.2:19099/identitytoolkit.googleapis.com");
    expect(urls[6]).toBe("http://127.0.0.1:1/securetoken.googleapis.com");
  });
});
