import { describe, expect, open, test } from "nsh/test";
import { EVENT_VECTORS } from "./contract/runner.vectors.gen";

async function results(entry: string, options: { platform?: "ios" | "android" } = {}): Promise<Record<string, unknown>> {
  const app = await open(entry, { clock: {}, ...options });
  await app.waitUntil(() => !app.texts().includes("running"));
  return JSON.parse(app.texts().join("")) as Record<string, unknown>;
}

const payloads = (event: string) => EVENT_VECTORS[`firebase.messaging.${event}`].payloads;

describe("messaging over a native module", () => {
  test("every event reaches its listener until it stops", async () => {
    const heard = await results("./messaging-native-app.tsx");
    expect(heard.messages).toEqual(payloads("message"));
    expect(heard.presses).toEqual(payloads("press"));
    expect(heard.opened).toEqual(payloads("press").flatMap(({ message }) => (message ? [message] : [])));
    expect(heard.tokens).toEqual(["fake-token"]);
    expect(heard.deleted).toEqual(["deleted"]);
    expect(heard.sent).toEqual(["messageId"]);
    expect(heard.sendErrors).toEqual([["messageId", "messaging/unknown"]]);
  });

  test("a message always has text data and a notification or null", async () => {
    const { looseMessage } = await results("./messaging-native-app.tsx");
    expect(looseMessage).toEqual([{ data: { n: "5", deep: '{"a":1}', text: "t" }, notification: null }]);
  });

  test("a listener that comes late hears the current registration, and none after it ended", async () => {
    const { registered } = await results("./messaging-native-app.tsx");
    expect(registered).toEqual([["first", "fake-token"], ["late", "fake-token"], ["gone", "fake-token"]]);
  });

  test("a background message is reported done once its handler ends", async () => {
    const run = await results("./messaging-native-app.tsx");
    const done = (result: string) => [{ name: "firebase.messaging.backgroundDone", args: { id: "id-1", result } }];
    expect(run.background).toEqual(done("newData"));
    expect(run.backgroundNoData).toEqual(done("noData"));
    expect(run.backgroundFailed).toEqual(done("failed"));
    expect(run.backgroundWaits).toEqual(["0", "1"]);
  });

  test("opening the notification settings is told once and reaches the handler", async () => {
    const { settings } = await results("./messaging-native-app.tsx");
    expect(settings).toEqual([[true, false], [null, "m"]]);
  });

  test("the first message and the permission come back whole", async () => {
    const run = await results("./messaging-native-app.tsx");
    expect(run.initial).toEqual([true, null]);
    expect(run.statuses).toEqual([[-1, 0, 1, 2, 3], { alert: "enabled" }, "granted"]);
    expect(run.requested).toEqual([
      -1,
      [{ name: "firebase.messaging.requestPermission", args: { provisional: true } }],
      "core/invalid-argument",
    ]);
  });

  test("wrong arguments are refused before the native call", async () => {
    const { refused } = await results("./messaging-native-app.tsx");
    const invalid = "core/invalid-argument";
    expect(refused).toEqual([
      [
        invalid,
        "messaging/invalid-topic",
        "messaging/invalid-topic",
        invalid,
        invalid,
        invalid,
        invalid,
        invalid,
        invalid,
        "core/unavailable",
      ],
      [],
    ]);
  });

  test("what is left out gets its default", async () => {
    const { defaults, badge } = await results("./messaging-native-app.tsx");
    expect(defaults).toEqual([
      {},
      {},
      { id: "i", name: "n", importance: 3 },
      { alert: true, badge: false, sound: false },
      { topic: "a-Z_0.~%" },
      { token: "0aFF", type: "unknown" },
    ]);
    expect(badge).toEqual([true, false]);
  });

  test("support on Android needs Play Services", async () => {
    expect((await results("./messaging-native-app.tsx")).supported).toEqual([true, false, false, 3]);
    expect((await results("./messaging-play-services-app.tsx", { platform: "android" })).android).toEqual([true, false, null, true]);
  });
});

describe("without a native module", () => {
  test("every call is unavailable and every subscription is a no-op", async () => {
    const run = await results("./messaging-unavailable-app.tsx");
    const codes = run.calls as Record<string, string>;
    expect(Object.keys(codes).length).toBe(40);
    expect(Object.entries(codes).filter(([, code]) => code !== "core/unavailable")).toEqual([]);
    expect(run.subscriptions).toEqual(Array(19).fill("answered"));
    expect(run.supported).toEqual([false, false, false, false]);
  });
});
