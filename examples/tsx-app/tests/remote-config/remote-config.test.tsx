import { describe, expect, open, test } from "nsh/test";
import type { App, StubRequest } from "nsh/test";
import { SDK_VERSION } from "nsh-firebase/core";

const ENTRY = "./App.tsx";
const T0 = 1_767_258_000_000;
const HOUR = 3_600_000;
const FID = "c0123456789abcdef-_xyz";
const FIS = "https://firebaseinstallations.googleapis.com/v1/projects/demo-nsh/installations";
const CONFIG = "https://firebaseremoteconfig.googleapis.com/v1/projects/demo-nsh/namespaces";
const REALTIME = "https://firebaseremoteconfigrealtime.googleapis.com/v1/projects/demo-nsh/namespaces";
const KEY = "?key=demo-nsh-fake-api-key";
const FETCH_URL = `${CONFIG}/firebase:fetch${KEY}`;
const STREAM_URL = `${REALTIME}/firebase:streamFetchInvalidations${KEY}`;
const RECORD = "nsh.firebase.remote-config.[DEFAULT].firebase";

type Stub = Record<string, unknown>;
type Route = Stub | ((request: StubRequest) => Stub);

const config = (greeting: string, version: number): Stub => ({
  status: 200,
  headers: { ETag: `etag-${version}` },
  body: { state: "UPDATE", entries: { greeting }, templateVersion: String(version) },
});

const inTurn = (...replies: Stub[]): Route => {
  let turn = 0;
  return () => replies[Math.min(turn++, replies.length - 1)];
};

const message = (body: unknown): string => JSON.stringify(body);

function network(fetchRoute: Route, streamRoute?: Route) {
  return {
    [`POST ${FIS}/*/authTokens:generate`]: { status: 200, body: { token: "fis-token", expiresIn: "604800s" } },
    [`POST ${FETCH_URL}`]: fetchRoute,
    ...(streamRoute ? { [`POST ${STREAM_URL}`]: streamRoute } : {}),
  } as never;
}

const REGISTERED = {
  "nsh.firebase.installations.[DEFAULT]": JSON.stringify({ v: 1, fid: FID, refreshToken: "refresh" }),
};

interface Start {
  fetch?: Route;
  stream?: Route;
  storage?: Record<string, string>;
  params?: Record<string, string>;
  time?: number;
}

const start = ({ fetch = config("hello", 1), stream, storage = {}, params = {}, time = T0 }: Start = {}): Promise<App> =>
  open(ENTRY, {
    clock: { time },
    network: network(fetch, stream),
    storage: { ...REGISTERED, ...storage },
    host: { params },
  });

const sentTo = (app: App, url: string) => app.requests().filter((request) => request.url === url);

const header = (request: StubRequest, name: string) =>
  Object.entries(request.headers).find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1];

const bodyOf = (request: StubRequest) => JSON.parse(request.body ?? "{}");

describe("remote config over REST", () => {
  test("a fetch sends the installation and the reply activates", async () => {
    const app = await start();
    await app.press("id:defaults");
    await app.waitFor("text:1 default 3 true static");
    await app.press("id:fetch");
    await app.waitFor("text:2 done");
    const [request] = sentTo(app, FETCH_URL);
    expect(header(request, "If-None-Match")).toBe("*");
    expect(header(request, "Content-Type")).toBe("application/json");
    expect(bodyOf(request)).toEqual({
      sdk_version: SDK_VERSION,
      app_instance_id: FID,
      app_instance_id_token: "fis-token",
      app_id: "1:000000000000:web:demo-nsh",
      language_code: "en-US",
      country_code: "US",
      time_zone: "UTC",
      app_version: "0.1.0",
      app_build: "1",
      package_name: "dev.nsh.firebase.remoteconfig",
    });
    await app.press("id:values");
    await app.waitFor("text:3 greeting=default/default count=3/default on=true/default");
    await app.press("id:activate");
    await app.waitFor("text:4 true");
    await app.press("id:values");
    await app.waitFor("text:5 greeting=hello/remote count=3/default on=true/default");
    await app.press("id:activate");
    await app.waitFor("text:6 false");
    await app.press("id:status");
    await app.waitFor(`text:7 success {"lastFetchStatus":"success","fetchTimeMillis":${T0}} ${T0}`);
  });

  test("a second fetch within the minimum interval sends nothing", async () => {
    const app = await start();
    await app.press("id:fetch");
    await app.waitFor("text:1 done");
    await app.press("id:fetch");
    await app.waitFor("text:2 done");
    expect(sentTo(app, FETCH_URL).length).toBe(1);
    await app.clock?.fastForward(12 * HOUR + 1000);
    await app.press("id:fetch");
    await app.waitFor("text:3 done");
    expect(sentTo(app, FETCH_URL).length).toBe(2);
  });

  test("a 304 keeps the config and renews its age", async () => {
    const app = await start({ fetch: inTurn(config("hello", 1), { status: 304, body: "" }) });
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.clock?.fastForward(12 * HOUR + 1000);
    await app.press("id:fetch-activate");
    await app.waitFor("text:2 false");
    expect(header(sentTo(app, FETCH_URL)[1], "If-None-Match")).toBe("etag-1");
    await app.press("id:values");
    await app.waitFor("text:3 greeting=hello/remote");
    await app.press("id:fetch");
    await app.waitFor("text:4 done");
    expect(sentTo(app, FETCH_URL).length).toBe(2);
  });

  test("a reply of no change or no template is read from its state", async () => {
    const app = await start({
      fetch: inTurn(
        config("hello", 1),
        { status: 200, body: { state: "NO_CHANGE" } },
        { status: 200, headers: { ETag: "etag-2" }, body: { state: "NO_TEMPLATE" } },
      ),
    });
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.press("id:fetch-now");
    await app.waitFor("text:2 done");
    await app.press("id:activate");
    await app.waitFor("text:3 false");
    await app.press("id:fetch-now");
    await app.waitFor("text:4 done");
    await app.press("id:activate");
    await app.waitFor("text:5 true");
    await app.press("id:values");
    await app.waitFor("text:/^6 ?$/");
  });

  test("a 429 holds later fetches back until the service's time passes", async () => {
    const app = await start({
      fetch: inTurn({ status: 429, headers: { "Retry-After": "120" }, body: "" }, config("hello", 1)),
    });
    await app.press("id:fetch");
    await app.waitFor("text:1 remote-config/throttled");
    await app.press("id:fetch-now");
    await app.waitFor("text:2 remote-config/throttled");
    await app.press("id:status");
    await app.waitFor("text:/^3 throttled /");
    expect(sentTo(app, FETCH_URL).length).toBe(1);
    await app.clock?.fastForward(121_000);
    await app.press("id:fetch");
    await app.waitFor("text:4 done");
    expect(sentTo(app, FETCH_URL).length).toBe(2);
  });

  test("a backoff outlives the app", async () => {
    const first = await start({ fetch: { status: 429, headers: { "Retry-After": "120" }, body: "" } });
    await first.press("id:fetch");
    await first.waitFor("text:1 remote-config/throttled");
    const second = await start({ storage: first.storage(), time: T0 + 60_000 });
    await second.press("id:fetch");
    await second.waitFor("text:1 remote-config/throttled");
    expect(sentTo(second, FETCH_URL)).toEqual([]);
  });

  test("the service's failures keep their own codes", async () => {
    const failures: [Stub, string][] = [
      [{ status: 403, body: "" }, "remote-config/forbidden"],
      [{ status: 400, body: "" }, "remote-config/fetch-failed"],
      [{ status: 503, body: "" }, "remote-config/fetch-failed"],
      [{ status: 200, body: "<html>" }, "remote-config/fetch-failed"],
      [{ error: "the connection was reset" }, "core/network"],
    ];
    for (const [reply, code] of failures) {
      const app = await start({ fetch: reply });
      await app.press("id:fetch");
      await app.waitFor(`text:1 ${code}`);
      await app.press("id:status");
      await app.waitFor("text:/^2 failure /");
    }
  });

  test("a fetch the service does not answer ends at its timeout", async () => {
    const app = await start({ fetch: { ...config("hello", 1), delay: 600_000 } });
    await app.press("id:settings");
    await app.waitFor('text:1 {"minimumFetchIntervalMillis":1000,"fetchTimeoutMillis":2000} core/invalid-argument');
    await app.press("id:fetch");
    await app.clock?.runFor(2_100);
    await app.waitFor("text:2 remote-config/fetch-timeout");
  });

  test("the fetched and active config outlive the app", async () => {
    const first = await start();
    await first.press("id:fetch-activate");
    await first.waitFor("text:1 true");
    const storage = first.storage();
    expect(JSON.parse(storage[RECORD])).toMatchObject({
      v: 1,
      appId: "1:000000000000:web:demo-nsh",
      status: "success",
      fetchTimeMs: T0,
      active: { greeting: "hello" },
      activeEtag: "etag-1",
      activeVersion: 1,
    });
    const second = await start({ storage, time: T0 + HOUR });
    await second.press("id:ready");
    await second.waitFor("text:1 done");
    await second.press("id:values");
    await second.waitFor("text:2 greeting=hello/remote");
    await second.press("id:fetch");
    await second.waitFor("text:3 done");
    expect(sentTo(second, FETCH_URL)).toEqual([]);
  });

  test("a corrupt record or another app's record starts over", async () => {
    for (const record of ["{", JSON.stringify({ v: 1, appId: "another", signals: {} })]) {
      const app = await start({ storage: { [RECORD]: record } });
      await app.press("id:fetch-activate");
      await app.waitFor("text:1 true");
    }
  });

  test("a store that rejects leaves the config in memory", async () => {
    const app = await start({ params: { client: "rejecting" } });
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.press("id:values");
    await app.waitFor("text:2 greeting=hello/remote");
  });

  test("custom signals travel with the next fetch", async () => {
    const app = await start();
    await app.press("id:bad-signals");
    await app.waitFor(`text:1 ${Array(4).fill("core/invalid-argument").join(" ")}`);
    await app.press("id:signals");
    await app.waitFor("text:2 done");
    await app.press("id:fetch");
    await app.waitFor("text:3 done");
    expect(bodyOf(sentTo(app, FETCH_URL)[0]).custom_signals).toEqual({ tier: "gold", level: "2" });
  });

  test("a reset forgets everything", async () => {
    const app = await start();
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.press("id:reset");
    await app.waitFor("text:2 |no_fetch_yet");
    await app.press("id:fetch-activate");
    await app.waitFor("text:3 true");
    expect(header(sentTo(app, FETCH_URL)[1], "If-None-Match")).toBe("*");
  });

  test("a template id fetches another namespace", async () => {
    const app = await open(ENTRY, {
      clock: { time: T0 },
      network: {
        [`POST ${FIS}/*/authTokens:generate`]: { status: 200, body: { token: "fis-token", expiresIn: "604800s" } },
        [`POST ${CONFIG}/other:fetch${KEY}`]: config("other", 1),
      } as never,
      storage: REGISTERED,
      host: { params: { client: "template" } },
    });
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.press("id:values");
    await app.waitFor("text:2 greeting=other/remote");
  });

  test("an initial fetch response is active at once", async () => {
    const app = await start({ params: { client: "initial" } });
    await app.press("id:values");
    await app.waitFor("text:1 greeting=from the server/remote");
    await app.press("id:fetch");
    await app.waitFor("text:2 done");
    expect(app.requests()).toEqual([]);
    await app.press("id:again");
    await app.waitFor("text:3 true core/invalid-argument");
  });

  test("defaults from a resource need the native SDK", async () => {
    const app = await start();
    await app.press("id:resource");
    await app.waitFor("text:1 core/unavailable");
    await app.press("id:supported");
    await app.waitFor("text:2 true string");
  });
});

describe("remote config updates over the stream", () => {
  const invalidation = (version: number, extra: Stub = {}) => ({
    status: 200,
    body: message([{ latestTemplateVersionNumber: String(version), ...extra }]).slice(0, 20),
    parts: [{ body: message([{ latestTemplateVersionNumber: String(version), ...extra }]).slice(20), delay: 100 }],
    open: true,
  });

  test("an invalidation fetches the new template and names the changed keys", async () => {
    const app = await start({ fetch: inTurn(config("hello", 1), config("bye", 2)), stream: invalidation(2) });
    await app.press("id:fetch-activate");
    await app.waitFor("text:1 true");
    await app.press("id:listen");
    await app.clock?.runFor(4_500);
    await app.waitFor("text:updates: [greeting]");
    const [request] = sentTo(app, STREAM_URL);
    expect(header(request, "X-Goog-Firebase-Installations-Auth")).toBe("fis-token");
    expect(header(request, "If-None-Match")).toBe("etag-1");
    expect(bodyOf(request)).toEqual({
      project: "demo-nsh",
      namespace: "firebase",
      lastKnownVersionNumber: 1,
      appId: "1:000000000000:web:demo-nsh",
      sdkVersion: SDK_VERSION,
      appInstanceId: FID,
    });
    await app.press("id:values");
    await app.waitFor("text:/greeting=hello\\/remote/");
    await app.press("id:activate");
    await app.press("id:values");
    await app.waitFor("text:/greeting=bye\\/remote/");
    expect(sentTo(app, STREAM_URL).length).toBe(1);
  });

  test("a template that never arrives is an error after three tries", async () => {
    const app = await start({ stream: invalidation(2) });
    await app.press("id:listen");
    await app.clock?.runFor(13_000);
    await app.waitFor("text:updates: remote-config/not-fetched");
    expect(sentTo(app, FETCH_URL).length).toBe(3);
  });

  test("a disabled service and a refused stream end the updates", async () => {
    const endings: [Stub, string][] = [
      [{ status: 200, body: message([{ featureDisabled: true }]), open: true }, "remote-config/unavailable"],
      [{ status: 403, body: "" }, "remote-config/stream-error"],
    ];
    for (const [stream, code] of endings) {
      const app = await start({ stream });
      await app.press("id:listen");
      await app.waitFor(`text:updates: ${code}`);
      await app.clock?.runFor(5_000);
      expect(sentTo(app, STREAM_URL).length).toBe(1);
    }
  });

  test("a message that is not JSON is reported and the stream goes on", async () => {
    const app = await start({ stream: { status: 200, body: "{nope}", open: true } });
    await app.press("id:listen");
    await app.waitFor("text:updates: remote-config/message-invalid");
    expect(sentTo(app, STREAM_URL).length).toBe(1);
  });

  test("a stream that closes is opened again", async () => {
    const app = await start({ stream: { status: 200, body: "[]" } });
    await app.press("id:listen");
    await app.waitUntil(() => sentTo(app, STREAM_URL).length === 1);
    await app.clock?.runFor(1_500);
    expect(sentTo(app, STREAM_URL).length).toBe(2);
  });

  test("a stream that cannot connect backs off and gives up after eight tries", async () => {
    const app = await start({ stream: { status: 503, body: "" } });
    await app.press("id:listen");
    await app.waitUntil(() => sentTo(app, STREAM_URL).length === 1);
    await app.clock?.runFor(25_000);
    expect(sentTo(app, STREAM_URL).length).toBe(1);
    for (let turn = 0; turn < 8; turn += 1) await app.clock?.fastForward(4 * HOUR);
    await app.waitFor("text:updates: remote-config/stream-error");
    expect(sentTo(app, STREAM_URL).length).toBe(8);
  });

  test("the interval the service asks for is waited out", async () => {
    const stream = { status: 200, body: message([{ retryIntervalSeconds: "60" }]) };
    const app = await start({ stream });
    await app.press("id:listen");
    await app.waitUntil(() => sentTo(app, STREAM_URL).length === 1);
    await app.clock?.runFor(30_000);
    expect(sentTo(app, STREAM_URL).length).toBe(1);
    await app.clock?.runFor(31_000);
    expect(sentTo(app, STREAM_URL).length).toBe(2);
  });

  test("the last listener to leave and a deleted app stop the stream", async () => {
    for (const action of ["unlisten", "delete-app"]) {
      const app = await start({ stream: { status: 200, body: "[]" } });
      await app.press("id:listen");
      await app.waitUntil(() => sentTo(app, STREAM_URL).length === 1);
      await app.press(`id:${action}`);
      await app.clock?.runFor(10_000);
      expect(sentTo(app, STREAM_URL).length).toBe(1);
      await app.waitFor("text:updates:");
    }
  });
});

describe("remote config through a native host", () => {
  const handlers = {
    "firebase.remote-config.ensureInitialized": {},
    "firebase.remote-config.getAll": { values: { greeting: { value: "native", source: "remote" } } },
    "firebase.remote-config.info": { lastFetchStatus: "throttled", fetchTimeMs: 77 },
    "firebase.remote-config.fetch": { lastFetchStatus: "success", fetchTimeMs: 88 },
    "firebase.remote-config.configure": {},
    "firebase.remote-config.setCustomSignals": {},
    "firebase.remote-config.setDefaultsFromResource": {},
    "firebase.remote-config.reset": {},
    "firebase.remote-config.startUpdates": {},
    "firebase.remote-config.stopUpdates": {},
  };
  const native = () => open(ENTRY, { clock: { time: T0 }, host: { handlers } });
  const callsTo = (app: App, name: string) =>
    app.host.calls().filter((call) => call.name === `firebase.remote-config.${name}`);

  test("the sync reads see what the host last answered", async () => {
    const app = await native();
    await app.press("id:ready");
    await app.waitFor("text:1 done");
    await app.press("id:values");
    await app.waitFor("text:2 greeting=native/remote");
    await app.press("id:status");
    await app.waitFor('text:3 throttled {"lastFetchStatus":"throttled","fetchTimeMillis":77} 77');
    await app.press("id:fetch");
    await app.waitFor("text:4 done");
    await app.press("id:settings");
    await app.waitFor('text:5 {"minimumFetchIntervalMillis":1000,"fetchTimeoutMillis":2000} core/invalid-argument');
    await app.press("id:signals");
    await app.waitFor("text:6 done");
    await app.press("id:resource");
    await app.waitFor("text:7 done");
    await app.press("id:reset");
    await app.waitFor("text:8 |no_fetch_yet");
    expect(callsTo(app, "fetch")).toEqual([{ name: "firebase.remote-config.fetch", data: {} }]);
    expect(callsTo(app, "configure").map((call) => call.data)).toEqual([
      { minimumFetchIntervalMs: 1000, fetchTimeoutMs: 2000 },
    ]);
    expect(callsTo(app, "setCustomSignals").map((call) => call.data)).toEqual([
      { signals: { tier: "gold", level: 2, dropped: null } },
    ]);
    expect(callsTo(app, "setDefaultsFromResource").map((call) => call.data)).toEqual([
      { name: "remote_config_defaults" },
    ]);
    expect(app.requests()).toEqual([]);
  });

  test("the host's updates reach the observers until the last one leaves", async () => {
    const app = await native();
    await app.press("id:listen");
    await app.host.send("firebase.remote-config.updated", { app: "[DEFAULT]", keys: ["greeting"] });
    await app.host.send("firebase.remote-config.updated", { app: "other", keys: ["ignored"] });
    await app.host.send("firebase.remote-config.updateError", {
      app: "[DEFAULT]",
      code: "remote-config/stream-error",
      message: "the stream broke",
    });
    await app.waitFor("text:updates: [greeting] remote-config/stream-error");
    await app.press("id:unlisten");
    await app.host.send("firebase.remote-config.updated", { app: "[DEFAULT]", keys: ["late"] });
    await app.waitFor("text:updates: [greeting] remote-config/stream-error");
    expect(callsTo(app, "startUpdates").length).toBe(1);
    expect(callsTo(app, "stopUpdates").length).toBe(1);
  });
});
