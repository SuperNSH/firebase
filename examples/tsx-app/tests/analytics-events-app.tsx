import { mount, signal, Text } from "nsh";
import * as firebase from "nsh-firebase/analytics";
import type { Analytics, Batch, EventParams } from "nsh-firebase/analytics";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import expected from "./analytics-events.json";

type Helper = (analytics: Analytics, params: EventParams) => Promise<void>;

const helpers = firebase as unknown as Record<string, Helper>;

const line = signal("running");
mount(() => <Text testID="events">{line()}</Text>);

const sent: Batch[] = [];
const analytics = firebase.getAnalytics(initializeApp(demoOptions()), {
  transport: {
    send: async (batch) => {
      sent.push(batch);
    },
  },
  maxQueueSize: 100,
});

function refusal(run: () => unknown): string {
  try {
    run();
    return "accepted";
  } catch (error) {
    return (error as { code: string }).code;
  }
}

void (async () => {
  for (const [helper, { params }] of Object.entries(expected)) await helpers[helper](analytics, params);
  await firebase.logAppOpen(analytics);
  await firebase.logTutorialBegin(analytics);
  await firebase.logTutorialComplete(analytics);
  await firebase.logViewCart(analytics, { coupon: undefined, promo: "spring" });
  const refused = [
    refusal(() => firebase.logPurchase(analytics, { value: 1.5 })),
    refusal(() => helpers.logLogin(analytics, {})),
    refusal(() => analytics.logEvent("custom", { items: ["sku-1"] })),
    refusal(() => analytics.logEvent("custom", { items: [{ item_id: "sku-1" }] })),
    refusal(() => analytics.setUserProperty("a".repeat(25), "x")),
    refusal(() => analytics.setUserProperty("firebase_x", "x")),
    refusal(() => firebase.initiateOnDeviceConversionMeasurementWithPhoneNumber(analytics, "555")),
    refusal(() => firebase.initiateOnDeviceConversionMeasurementWithHashedPhoneNumber(analytics, "+14155550101")),
  ];
  const purchase = await firebase.logInAppPurchase(analytics, { product_id: "gold" }).then(
    () => "logged",
    (error: { code: string }) => error.code,
  );
  await (analytics as firebase.QueuedAnalytics).flush();
  const events = sent.flatMap((batch) => batch.events.map(({ name, params }) => ({ event: name, params })));
  line.set(JSON.stringify({ events, refused, purchase }));
})().catch((error) => line.set(`stopped: ${error}`));
