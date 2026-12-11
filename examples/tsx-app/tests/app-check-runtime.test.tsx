import { describe, expect, open, test, type App, type OpenOptions } from "nsh/test";
import schedule from "../../../contract/engine-vectors/app-check/schedule.json";

const ENTRY = "./app-check-runtime-app.tsx";
const BASE = "http://127.0.0.1:19191/v1/projects/demo-nsh/apps/1:000000000000:web:demo-nsh";
const KEY = "key=demo-nsh-fake-api-key";
const MINUTE = 60_000;
const UNAVAILABLE = "core/unavailable";

const route = (method: string) => `POST ${BASE}:${method}?${KEY}`;
const answer = (token: string) => ({ status: 200, body: JSON.stringify({ token, ttl: "3600s" }) });

async function started(options: OpenOptions = {}): Promise<App> {
  return open(ENTRY, { clock: {}, height: 2000, ...options });
}

async function finish(app: App, scenario: string): Promise<unknown> {
  await app.press(`id:${scenario}`);
  await app.waitUntil(() => !app.texts().includes("running"), { timeout: 60_000 });
  return JSON.parse(app.texts()[0]);
}

const run = async (scenario: string, options: OpenOptions = {}) => finish(await started(options), scenario);

describe("app-check tokens", () => {
  test("callers share one request in flight", async () => {
    expect(await run("inFlight")).toEqual([
      ["token-1", "token-1", "token-1", "token-1"],
      ["token-2", "token-2"],
      2,
    ]);
  });

  test("a limited-use token is asked for each time and never kept", async () => {
    expect(await run("limitedUse")).toEqual(["token-1", "token-2", "token-3", "token-1", [false, true, true]]);
  });

  test("a request carries the token once App Check is initialized", async () => {
    expect(await run("header")).toEqual([null, "token-1", true]);
  });

  test("listeners hear each new token once, and one that throws silences none", async () => {
    expect(await run("listeners")).toEqual(["token-1", "token-2"]);
  });

  test("a new listener hears the token that is still valid", async () => {
    expect(await run("replayed")).toEqual(["token-1"]);
  });

  test("a failing provider gives a code, and never its message", async () => {
    expect(await run("failures")).toEqual([
      [
        "app-check/token-error",
        "app-check/token-error",
        "app-check/token-error",
        "app-check/invalid-response",
        "app-check/invalid-response",
        "core/timeout",
      ],
      6,
      false,
    ]);
  });

  test("a store that fails or hangs costs no token", async () => {
    expect(await run("stores")).toEqual(Array(6).fill("ok token-1"));
  });

  test("the cache belongs to a project and an app id", async () => {
    expect(await run("keyed")).toEqual([["mine", "theirs", "mine"], true]);
  });

  test("a wrong setup is refused with a code", async () => {
    expect(await run("invalid")).toEqual([
      "app-check/invalid-argument",
      "app-check/invalid-argument",
      "app-check/invalid-argument",
      "app-check/invalid-argument",
      "app-check/invalid-argument",
      "app-check/provider-not-ready",
      "app-check/needs-attestation",
    ]);
  });

  test("a deleted app stops refreshing", async () => {
    expect(await run("deleted")).toEqual(["core/app-deleted", "core/app-deleted", 1]);
  });

  test("a second activation replaces the first", async () => {
    expect(await run("replaced")).toEqual(["second", true, 1]);
  });
});

describe("app-check auto refresh", () => {
  test("auto refresh asks for the first token itself", async () => {
    expect(await run("eager")).toEqual([0, 1]);
  });

  test("a first token that fails is asked for again", async () => {
    const app = await started();
    await app.press("id:waiting");
    await app.waitFor("text:failed");
    await app.clock!.fastForward(31_000);
    await app.waitFor("text:failed token-2");
  });

  test("a token refreshes before it expires, until refreshing is turned off", async () => {
    const app = await started();
    await app.press("id:refreshing");
    await app.waitFor("text:token-1");
    await app.clock!.fastForward(34 * MINUTE);
    await app.waitFor("text:token-1");
    await app.clock!.fastForward(MINUTE + 1_000);
    await app.waitFor("text:token-1 token-2");
    await app.clock!.fastForward(36 * MINUTE);
    await app.waitFor("text:token-1 token-2 token-3");
    await app.press("id:stop");
    await app.clock!.fastForward(600 * MINUTE);
    await app.waitFor("text:token-1 token-2 token-3");
  });

  for (const { ttlMs, delayMs } of schedule.refresh) {
    test(`a token of ${ttlMs} ms refreshes after ${delayMs} ms`, async () => {
      const app = await started();
      await app.press(`id:ttl-${ttlMs}`);
      await app.waitFor("text:token-1");
      await app.clock!.fastForward(delayMs - 1_000);
      await app.waitFor("text:token-1");
      await app.clock!.fastForward(1_500);
      await app.waitFor("text:token-1 token-2");
    });
  }

  test("a failed refresh is tried again, later each time", async () => {
    const app = await started();
    await app.press("id:refreshingOffline");
    await app.waitFor("text:token-1");
    await app.clock!.fastForward(35 * MINUTE + 1_000);
    await app.waitFor("text:token-1 failed");
    await app.clock!.fastForward(25_000);
    await app.waitFor("text:token-1 failed");
    await app.clock!.fastForward(6_000);
    await app.waitFor("text:token-1 failed failed");
    await app.clock!.fastForward(55_000);
    await app.waitFor("text:token-1 failed failed");
    await app.clock!.fastForward(6_000);
    await app.waitFor("text:token-1 failed failed token-4");
  });
});

describe("app-check providers", () => {
  for (const platform of ["linux", "windows", "macos", "web", "ios", "android"] as const) {
    test(`device attestation without a native module is unavailable on ${platform}`, async () => {
      expect(await run("desktop", { platform })).toEqual([UNAVAILABLE, "null"]);
    });
  }

  test("a 0.2.0 host attests nothing, and leaves the debug provider to the exchange", async () => {
    const host = { handlers: { "firebase.appCheck.getToken": { token: "host" } } };
    expect(await run("desktop", { host })).toEqual([UNAVAILABLE, "null"]);
    const network = { [route("exchangeDebugToken")]: answer("debugged") };
    expect(await run("debug", { host, network })).toEqual(["ok debugged", "ok debugged", "app-check/invalid-argument"]);
  });

  test("a native module given late attests the next token", async () => {
    expect(await run("late")).toEqual([UNAVAILABLE, "ok attested", "attested"]);
  });

  test("a native provider is activated once and answers every call", async () => {
    expect(await run("native")).toEqual([
      { token: "attested", expiresAtMs: 5 },
      ["attested", "renewed"],
      [
        { name: "firebase.appCheck.activate", args: { provider: "playIntegrity", autoRefresh: true } },
        { name: "firebase.appCheck.getToken", args: { forceRefresh: true } },
        { name: "firebase.appCheck.getToken", args: { limitedUse: true } },
        { name: "firebase.appCheck.setAutoRefresh", args: { enabled: false } },
      ],
    ]);
  });

  const activated = (args: object) => ["ok ", [{ name: "firebase.appCheck.activate", args: { ...args, autoRefresh: true } }]];

  test("a platform provider picks the one of its platform", async () => {
    expect(await run("platform", { platform: "ios" })).toEqual(activated({ provider: "appAttestWithDeviceCheckFallback" }));
    expect(await run("platform", { platform: "android" })).toEqual(activated({ provider: "playIntegrity" }));
    expect(await run("platform", { platform: "web" })).toEqual(
      activated({ provider: "recaptchaEnterprise", siteKey: "site-key" }),
    );
    expect(await run("platform", { platform: "windows" })).toEqual(
      activated({ provider: "debug", debugToken: "windows-debug" }),
    );
    expect(await run("platform", { platform: "linux" })).toEqual([UNAVAILABLE, []]);
  });

  test("an app without data collection does not refresh on its own", async () => {
    expect(await run("collection")).toEqual([
      { name: "firebase.appCheck.activate", args: { app: "quiet", provider: "appAttest", autoRefresh: false } },
    ]);
  });

  test("reCAPTCHA runs in the page, and a refused exchange is held back", async () => {
    let asked = 0;
    const app = await started({
      network: {
        [route("exchangeRecaptchaV3Token")]: () => {
          asked += 1;
          return asked === 1 ? { status: 503, body: "{}" } : answer("v3");
        },
        [route("exchangeRecaptchaEnterpriseToken")]: answer("enterprise"),
      },
    });
    const claim = (enterprise: boolean) => ({
      name: "firebase.auth.recaptcha",
      args: { siteKey: "site-key", action: "fire_app_check", enterprise },
    });
    expect(await finish(app, "recaptcha")).toEqual([
      "app-check/exchange-failed",
      "app-check/throttled",
      "ok v3",
      "ok enterprise",
      "app-check/token-error",
      [claim(false), claim(false), claim(true)],
    ]);
    expect(app.requests().map(({ body }) => JSON.parse(String(body)))).toEqual([
      { recaptcha_v3_token: "claim" },
      { recaptcha_v3_token: "claim" },
      { recaptcha_enterprise_token: "claim", limited_use: true },
    ]);
  });

  test("a debug provider exchanges its token, and a limited-use one says so", async () => {
    const app = await started({ network: { [route("exchangeDebugToken")]: answer("debugged") } });
    expect(await finish(app, "debug")).toEqual(["ok debugged", "ok debugged", "app-check/invalid-argument"]);
    expect(app.requests().map(({ body }) => JSON.parse(String(body)))).toEqual([
      { debug_token: "demo-nsh-fake-debug-token" },
      { debug_token: "demo-nsh-fake-debug-token", limited_use: true },
    ]);
  });

  test("the exchange says which app it is for, for a restricted key", async () => {
    const app = await started({ network: { [route("exchangeDebugToken")]: answer("debugged") } });
    expect(await finish(app, "restricted")).toBe("ok debugged");
    const headers = app.requests()[0].headers;
    const named = (wanted: string) => Object.entries(headers).find(([name]) => name.toLowerCase() === wanted)?.[1];
    expect(named("x-android-package")).toBe("dev.nsh.demo");
    expect(named("x-android-cert")).toBe("00");
  });
});
