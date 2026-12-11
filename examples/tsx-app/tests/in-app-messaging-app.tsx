import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  getInAppMessaging,
  type InAppMessage,
  isAutomaticDataCollectionEnabled,
  isMessagesDisplaySuppressed,
  setAutomaticDataCollectionEnabled,
  setMessagesDisplaySuppressed,
  triggerEvent,
} from "nsh-firebase/in-app-messaging";
import { codeOf, eventPayloads, fakeNative, runScenarios, settle } from "./messaging-fake";

const NAME = "firebase.inAppMessaging.";

initializeApp(demoOptions());
const native = fakeNative(["inAppMessaging"]);
const inApp = getInAppMessaging();

async function hear<T>(event: string, listen: (push: (value: T) => void) => () => void): Promise<T[]> {
  const heard: T[] = [];
  const off = listen((value) => heard.push(value));
  for (const payload of eventPayloads(NAME + event)) native.emit(NAME + event, payload);
  off();
  native.emit(NAME + event, eventPayloads(NAME + event)[0]);
  const drain = listen(() => {});
  await settle();
  drain();
  return heard;
}

function display(message: unknown): InAppMessage {
  const heard: InAppMessage[] = [];
  const off = inApp.onMessageDisplay((shown) => heard.push(shown));
  native.emit(`${NAME}display`, { message });
  off();
  return heard[0];
}

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios({
  events: async () => [
    await hear("impression", (push) => inApp.onMessageImpression(push)),
    await hear("clicked", (push) => inApp.onMessageClicked(push)),
    await hear("dismissed", (push) => inApp.onMessageDismissed(push)),
    await hear("displayError", (push) => inApp.onMessageDisplayError(({ campaign, error }) => push([campaign.campaignId, error.code]))),
    await hear("display", (push) => inApp.onMessageDisplay(({ content }) => push(content))),
  ],
  shown: async () => {
    const content = { campaign: { campaignId: "c1" }, messageType: "card", title: { text: "Hi" } };
    const clicked = display(content);
    const dismissed = display(content);
    const broken = display(content);
    native.calls.length = 0;
    await clicked.impress();
    await clicked.click({ id: "primary" });
    await clicked.dismiss();
    await dismissed.dismiss("swipe");
    await dismissed.reportError("late");
    await broken.reportError("no image");
    return [clicked.messageType, native.calls.map((call) => call.args)];
  },
  unnamed: async () => {
    const unnamed = display({});
    return [unnamed.messageType, await codeOf(() => unnamed.impress())];
  },
  modular: async () => {
    const status = [await isMessagesDisplaySuppressed(inApp), await isAutomaticDataCollectionEnabled(inApp)];
    native.calls.length = 0;
    await setMessagesDisplaySuppressed(inApp, false);
    await setAutomaticDataCollectionEnabled(inApp, false);
    await triggerEvent(inApp, "opened");
    return [status, native.calls];
  },
  refused: async () => [
    await codeOf(() => inApp.triggerEvent("")),
    await codeOf(() => inApp.setSuppressed(1 as never)),
    inApp.isSupported(),
  ],
}).then((result) => line.set(result));
