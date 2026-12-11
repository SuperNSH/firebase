import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "./crashlytics-entry.tsx";

const PURE =
  "core/unavailable (ERR_FEATURE_UNAVAILABLE_ON_PLATFORM): Firebase Crashlytics needs the native tier: iOS/Android host with firebase.crashlytics.* handlers (Crashlytics has no REST — no honest pure tier exists)";

const handlers = {
  "firebase.crashlytics.log": async () => ({}),
  "firebase.crashlytics.setUserId": async () => ({}),
  "firebase.crashlytics.setCustomKey": async () => ({}),
  "firebase.crashlytics.recordError": async () => ({}),
  "firebase.crashlytics.sendUnsentReports": async () => ({}),
  "firebase.crashlytics.didCrashDuringPreviousExecution": async () => ({ crashed: true }),
};

describe("crashlytics", () => {
  test("the native tier routes every call, and the wire names and args match the contract", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:log");
    await app.waitFor("text:log: ok");
    await app.press("id:user-id");
    await app.waitFor("text:user id: ok");
    await app.press("id:key");
    await app.waitFor("text:key: ok");
    await app.press("id:keys");
    await app.waitFor("text:keys: ok");
    await app.press("id:record-error");
    await app.waitFor("text:record error: ok");
    await app.press("id:record-error-stack");
    await app.waitFor("text:record error stack: ok");
    await app.press("id:send");
    await app.waitFor("text:send: ok");
    await app.press("id:did-crash");
    await app.waitFor("text:did crash: true");
    expect(crashlyticsCalls(app)).toEqual([
      { name: "firebase.crashlytics.log", data: { message: "payment screen shown" } },
      { name: "firebase.crashlytics.setUserId", data: { id: "user-41" } },
      { name: "firebase.crashlytics.setCustomKey", data: { key: "difficulty", value: "hard" } },
      { name: "firebase.crashlytics.setCustomKey", data: { key: "level", value: 7 } },
      { name: "firebase.crashlytics.setCustomKey", data: { key: "paid", value: true } },
      {
        name: "firebase.crashlytics.recordError",
        data: { code: 401, message: "payment declined" },
      },
      {
        name: "firebase.crashlytics.recordError",
        data: {
          code: 500,
          message: "boom",
          stack: "at run (app.tsx:1)",
          frames: [{ file: "app.tsx", line: 1, method: "run" }],
        },
      },
      { name: "firebase.crashlytics.sendUnsentReports", data: {} },
      { name: "firebase.crashlytics.didCrashDuringPreviousExecution", data: {} },
    ]);
  });

  test("didCrashDuringPreviousExecution reports a clean previous run too", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          ...handlers,
          "firebase.crashlytics.didCrashDuringPreviousExecution": async () => ({ crashed: false }),
        },
      },
    });
    await app.press("id:did-crash");
    await app.waitFor("text:did crash: false");
  });

  test("a reply without a crashed flag is a host error, not a silent false", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          ...handlers,
          "firebase.crashlytics.didCrashDuringPreviousExecution": async () => ({}),
        },
      },
    });
    await app.press("id:did-crash");
    await app.waitFor(
      "text:did crash: core/host-error: `firebase.crashlytics.didCrashDuringPreviousExecution` answered without a crashed flag",
    );
  });

  test("a failing handler surfaces the host error with its message", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.crashlytics.recordError": async () => {
            throw new Error("crashlytics not initialized: fake project");
          },
        },
      },
    });
    await app.press("id:record-error");
    await app.waitFor(
      "text:/^record error: core\\/host-error \\(ERR_NSH_HOST_ERROR\\).*crashlytics not initialized/",
    );
  });

  test("a non-scalar custom key value is refused before the host", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:key-bad");
    await app.waitFor(
      "text:key bad: core/invalid-argument: crashlytics custom keys take a string, number or boolean",
    );
    expect(crashlyticsCalls(app)).toEqual([]);
  });

  test("a thrown error is recorded with its name, code and frames", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:record-thrown");
    await app.waitFor("text:record thrown: ok");
    const [call] = crashlyticsCalls(app);
    const data = call.data as Record<string, unknown> & { frames: { file: string; line: number }[] };
    expect(data.message).toBe("thrown here");
    expect(data.name).toBe("TypeError");
    expect(data.code).toBe("E_SAMPLE");
    expect(data.fatal).toBe(true);
    expect(data.information).toEqual(["first", "2"]);
    expect(data.frames.length).toBeGreaterThan(0);
    expect(data.frames[0].line).toBeGreaterThan(0);
  });

  test("stacks of both engines' formats are read as frames", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:frames");
    await app.waitFor(
      'text:frames: [{"file":"app.js","line":3,"column":9,"method":"run"},{"file":"app.js","line":4,"column":1,"method":"<anonymous>"},{"file":"https://a.test/app.js","line":7,"column":2,"method":"load"}]',
    );
  });

  test("captured work records what it throws and still throws", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:capture");
    await app.waitFor("text:capture: sync boom, async boom, fine 3");
    await app.waitUntil(() => crashlyticsCalls(app).length === 2);
    expect(crashlyticsCalls(app).map((call) => (call.data as { message: string }).message)).toEqual([
      "sync boom",
      "async boom",
    ]);
  });

  test("the boundary shows its fallback and records the error", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:break");
    await app.waitFor("text:recovered from screen broke");
    await app.waitUntil(() => crashlyticsCalls(app).length === 1);
    expect((crashlyticsCalls(app)[0].data as { message: string }).message).toBe("screen broke");
  });

  test("the boundary still recovers without a native tier", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:break");
    await app.waitFor("text:recovered from screen broke");
  });

  test("a host from before a call existed is unavailable", async () => {
    const app: App = await open(ENTRY, { clock: {}, host: { handlers } });
    await app.press("id:crash");
    await app.waitFor("text:/^crash: core\\/unavailable/");
  });

  test("the pure tier rejects every call with the error naming what is missing", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    const calls: (readonly [string, string])[] = [
      ["id:log", `log: ${PURE}`],
      ["id:user-id", `user id: ${PURE}`],
      ["id:key", `key: ${PURE}`],
      ["id:keys", `keys: ${PURE}`],
      ["id:record-error", `record error: ${PURE}`],
      ["id:record-error-stack", `record error stack: ${PURE}`],
      ["id:send", `send: ${PURE}`],
      ["id:did-crash", `did crash: ${PURE}`],
    ];
    for (const [id, text] of calls) {
      await app.press(id);
      await app.waitFor(`text:${text}`);
    }
    await app.press("id:key-bad");
    await app.waitFor(
      "text:key bad: core/invalid-argument: crashlytics custom keys take a string, number or boolean",
    );
  });
});

function crashlyticsCalls(app: App) {
  return app.host.calls().filter((call) => call.name.startsWith("firebase.crashlytics."));
}
