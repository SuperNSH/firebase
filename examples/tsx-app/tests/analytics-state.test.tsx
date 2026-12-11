import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "./analytics-state-app.tsx";
const COLLECT = "POST http://127.0.0.1:18742/collect";
const MP = "POST http://127.0.0.1:18742/mp/collect?api_secret=fake&measurement_id=G-FAKE";

const network = { [COLLECT]: { status: 200, body: "{}" }, [MP]: { status: 204, body: "" } };

type Line = Record<string, unknown> & { name: string; params: Record<string, unknown>; client_id: string };

function lines(app: App): Line[] {
  return app
    .requests()
    .filter((request) => request.url.endsWith("/collect"))
    .flatMap((request) => (request.body ?? "").split("\n"))
    .map((line) => JSON.parse(line) as Line);
}

function stateOf(app: App): string {
  return app.texts().find((text) => /^\d+ /.test(text)) ?? "0 ";
}

async function press(app: App, id: string): Promise<string> {
  const before = stateOf(app);
  await app.press(`id:${id}`);
  await app.waitUntil(() => stateOf(app) !== before);
  return stateOf(app).replace(/^\d+ /, "");
}

describe("analytics state", () => {
  test("the collector sees one client id across restarts", async () => {
    const first = await open(ENTRY, { clock: {}, network });
    await press(first, "event");
    await press(first, "flush");
    const [before] = lines(first);
    expect(before.client_id).toMatch(/^[0-9a-f-]{36}$/);
    await first.waitUntil(() => Object.keys(first.storage()).includes("nsh.firebase.analytics.client_id"));

    const second = await open(ENTRY, { clock: {}, network, storage: first.storage() });
    await press(second, "event");
    await press(second, "flush");
    expect(lines(second)[0].client_id).toBe(before.client_id);

    const fresh = await open(ENTRY, { clock: {}, network });
    await press(fresh, "event");
    await press(fresh, "flush");
    expect(lines(fresh)[0].client_id).not.toBe(before.client_id);
  });

  test("unsent events, the user, defaults and the session come back after a restart", async () => {
    const first = await open(ENTRY, { clock: {} });
    await press(first, "user");
    await press(first, "event");
    const session = await press(first, "session");
    await first.waitUntil(() => (first.storage()["nsh.firebase.analytics.state"] ?? "").includes("saved_event"));

    const second = await open(ENTRY, { clock: {}, network, storage: first.storage() });
    await press(second, "event");
    await press(second, "flush");
    const sent = lines(second);
    expect(sent.map((line) => line.name)).toEqual(["saved_event", "saved_event"]);
    for (const line of sent) {
      expect(line.params).toEqual({ build: 7, step: 1 });
      expect(line.user_id).toBe("user-7");
      expect(line.user_properties).toEqual({ plan: { value: "pro" } });
      expect(String(line.session_id)).toBe(session);
    }
    await second.waitUntil(() => !(second.storage()["nsh.firebase.analytics.state"] ?? "").includes("saved_event"));
  });

  test("a second client does not send the first one's queue", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "event");
    await press(app, "second-client");
    await press(app, "flush");
    expect(lines(app)).toEqual([]);
    await app.clock!.runFor(10_001);
    expect(lines(app).length).toBe(1);
  });

  test("collection stays off after a restart until it is turned on", async () => {
    const first = await open(ENTRY, { clock: {} });
    await press(first, "collect-off");
    await press(first, "event");
    expect(await press(first, "count")).toBe("0/1");
    await first.waitUntil(() => (first.storage()["nsh.firebase.analytics.state"] ?? "").includes("false"));

    const second = await open(ENTRY, { clock: {}, network, storage: first.storage() });
    await press(second, "event");
    await press(second, "flush");
    expect(lines(second)).toEqual([]);
    await press(second, "collect-on");
    await press(second, "event");
    await press(second, "flush");
    expect(lines(second).length).toBe(1);
  });

  test("reset forgets the client, the user and the queue", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "user");
    await press(app, "event");
    const before = await press(app, "client");
    await press(app, "reset");
    const after = await press(app, "client");
    expect(after).not.toBe(before);
    expect(await press(app, "count")).toBe("0/0");
    await press(app, "event");
    await press(app, "flush");
    const [line] = lines(app);
    expect(line.client_id).toBe(after);
    expect(line.user_id).toBe(undefined);
    expect(line.params).toEqual({ step: 1 });
    expect(app.storage()["nsh.firebase.analytics.client_id"]).toBe(after);
  });

  test("a session ends after its timeout", async () => {
    const app = await open(ENTRY, { clock: {} });
    await press(app, "short-session");
    await press(app, "event");
    const first = await press(app, "session");
    await app.clock!.runFor(6_000);
    expect(await press(app, "session")).toBe("ok");
    await press(app, "event");
    expect(await press(app, "session")).not.toBe(first);
  });

  test("denied consent hides the app instance id", async () => {
    const app = await open(ENTRY, { clock: {} });
    await press(app, "deny");
    expect(await press(app, "client")).toBe("ok");
  });

  test("the app sends its queue when it goes to the background", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "event");
    expect(lines(app)).toEqual([]);
    await app.setLifecycle("background");
    await app.waitUntil(() => lines(app).length === 1);
  });

  test("the Measurement Protocol body carries the session, the engagement and debug mode", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "mp");
    await press(app, "debug");
    await press(app, "event");
    const session = await press(app, "session");
    await press(app, "flush");
    const request = app.requests().find(({ url }) => url.includes("/mp/collect"));
    const [event] = JSON.parse(request?.body ?? "{}").events;
    expect(event.params.session_id).toBe(session);
    expect(event.params.engagement_time_msec).toBeGreaterThan(0);
    expect(event.params.debug_mode).toBe(1);
    expect(event.params.step).toBe(1);
  });

  test("a native module answers instead of the Measurement Protocol", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "module");
    await press(app, "event");
    expect(await press(app, "module-calls")).toBe(
      'firebase.analytics.logEvent {"name":"saved_event","params":{"step":1}}',
    );
    expect(await press(app, "count")).toBe("0/0");
  });

  test("the observer logs one screen view per route shown", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "observe");
    await press(app, "flush");
    expect(lines(app).map((line) => [line.name, line.params])).toEqual([
      ["screen_view", { screen_name: "home" }],
      ["screen_view", { screen_name: "cart" }],
      ["screen_view", { screen_name: "home" }],
    ]);
  });

  test("a deleted app logs no more", async () => {
    const app = await open(ENTRY, { clock: {}, network });
    await press(app, "event");
    await press(app, "delete");
    expect(await press(app, "event")).toBe("core/app-deleted");
    await app.clock!.runFor(20_000);
    expect(lines(app)).toEqual([]);
  });
});
