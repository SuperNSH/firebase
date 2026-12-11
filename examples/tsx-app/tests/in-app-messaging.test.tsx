import { expect, open, test } from "nsh/test";
import { EVENT_VECTORS } from "./contract/runner.vectors.gen";

const payloads = (event: string) => EVENT_VECTORS[`firebase.inAppMessaging.${event}`].payloads;

async function results(): Promise<Record<string, unknown>> {
  const app = await open("./in-app-messaging-app.tsx", { clock: {} });
  await app.waitUntil(() => !app.texts().includes("running"));
  return JSON.parse(app.texts().join("")) as Record<string, unknown>;
}

test("every event reaches its listener until it stops", async () => {
  expect((await results()).events).toEqual([
    payloads("impression"),
    payloads("clicked"),
    payloads("dismissed"),
    [["campaignId", "messaging/unknown"]],
    payloads("display").map(({ message }) => message),
  ]);
});

test("a message the app displays reports one end", async () => {
  const { shown, unnamed } = await results();
  expect(shown).toEqual([
    "card",
    [
      { messageId: "c1", action: "impression" },
      { messageId: "c1", action: "click", detail: "primary" },
      { messageId: "c1", action: "dismiss", detail: "swipe" },
      { messageId: "c1", action: "error", detail: "no image" },
    ],
  ]);
  expect(unnamed).toEqual(["unknown", "core/invalid-argument"]);
});

test("the React Native Firebase functions reach the same calls", async () => {
  const { modular, refused } = await results();
  expect(modular).toEqual([
    [true, true],
    [
      { name: "firebase.inAppMessaging.setSuppressed", args: { suppressed: false } },
      { name: "firebase.inAppMessaging.setDataCollectionEnabled", args: { enabled: false } },
      { name: "firebase.inAppMessaging.triggerEvent", args: { name: "opened" } },
    ],
  ]);
  expect(refused).toEqual(["core/invalid-argument", "core/invalid-argument", true]);
});
