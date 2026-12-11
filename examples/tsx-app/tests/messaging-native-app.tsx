import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  AuthorizationStatus,
  getMessaging,
  hasPermission,
  isSupported,
  requestPermission,
  type Messaging,
} from "nsh-firebase/messaging";
import { callReplies, codeOf, eventPayloads, fakeNative, runScenarios, settle } from "./messaging-fake";

const NAME = "firebase.messaging.";

initializeApp(demoOptions());
const native = fakeNative(["messaging"]);
const messaging = getMessaging();

async function hear<T>(event: string, payloads: unknown[], listen: (push: (value: T) => void) => () => void): Promise<T[]> {
  const heard: T[] = [];
  const off = listen((value) => heard.push(value));
  for (const payload of payloads) native.emit(NAME + event, payload);
  off();
  native.emit(NAME + event, payloads[0]);
  const drain = listen(() => {});
  await settle();
  drain();
  return heard;
}

const every = (event: string) => eventPayloads(NAME + event);

const backgroundResult = async (handler: Parameters<Messaging["setBackgroundMessageHandler"]>[0]) => {
  native.calls.length = 0;
  messaging.setBackgroundMessageHandler(handler);
  native.emit(`${NAME}backgroundMessage`, every("backgroundMessage")[0]);
  await settle();
  return native.calls;
};

const scenarios: Record<string, () => Promise<unknown>> = {
  messages: () => hear("message", every("message"), (push) => messaging.onMessage(push)),
  looseMessage: () =>
    hear("message", [{ data: { n: 5, deep: { a: 1 }, text: "t" } }, "not a message"], (push) => messaging.onMessage(push)),
  presses: () => hear("press", every("press"), (push) => messaging.on("press", push)),
  opened: () => hear("press", every("press"), (push) => messaging.onNotificationOpenedApp(push)),
  tokens: () => hear("tokenRefreshed", [...every("tokenRefreshed"), { token: "" }], (push) => messaging.onTokenRefresh(push)),
  deleted: () => hear("deletedMessages", every("deletedMessages"), (push) => messaging.onDeletedMessages(() => push("deleted"))),
  sent: () => hear("messageSent", every("messageSent"), (push) => messaging.onMessageSent(push)),
  sendErrors: () =>
    hear("sendError", every("sendError"), (push) =>
      messaging.onSendError(({ messageId, error }) => push([messageId, error.code])),
    ),
  registered: async () => {
    const heard: unknown[] = [];
    messaging.onUnregistered((id) => heard.push(["gone", id]));
    messaging.onRegistered((id) => heard.push(["first", id]));
    native.emit(`${NAME}registered`, { token: "fake-token" });
    const off = messaging.onRegistered({ next: (id) => heard.push(["late", id]) });
    await settle();
    off();
    native.emit(`${NAME}unregistered`, {});
    messaging.onRegistered((id) => heard.push(["after", id]));
    await settle();
    return heard;
  },
  background: () => backgroundResult(async () => {}),
  backgroundNoData: () => backgroundResult(async () => "noData"),
  backgroundFailed: () =>
    backgroundResult(() => {
      throw new Error("the handler broke");
    }),
  backgroundWaits: async () => {
    const order: string[] = [];
    let finish: () => void = () => {};
    native.calls.length = 0;
    messaging.setBackgroundMessageHandler(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    native.emit(`${NAME}backgroundMessage`, every("backgroundMessage")[0]);
    await settle();
    order.push(String(native.calls.length));
    finish();
    await settle();
    order.push(String(native.calls.length));
    return order;
  },
  settings: async () => {
    native.emit(`${NAME}openSettings`, {});
    const opened = [await messaging.getDidOpenSettingsForNotification(), await messaging.getDidOpenSettingsForNotification()];
    const heard: unknown[] = [];
    messaging.setOpenSettingsForNotificationsHandler((message) => heard.push(message?.messageId ?? null));
    await settle();
    native.emit(`${NAME}openSettings`, { message: { messageId: "m", data: {}, notification: null } });
    return [opened, heard];
  },
  initial: async () => {
    const first = await messaging.getInitialNotification();
    native.replies[`${NAME}initialMessage`] = { message: null };
    return [JSON.stringify(first) === JSON.stringify(callReplies(`${NAME}initialMessage`)[0].message), await messaging.getInitialNotification()];
  },
  statuses: async () => {
    const found: unknown[] = [];
    for (const [permission, status] of [
      ["default", undefined],
      ["denied", undefined],
      ["granted", undefined],
      ["granted", "provisional"],
      ["granted", "ephemeral"],
    ]) {
      native.replies[`${NAME}permission`] = { permission, status, settings: { alert: "enabled" } };
      found.push(await hasPermission(messaging));
    }
    return [found, (await messaging.getNotificationSettings()).settings, await messaging.permission()];
  },
  requested: async () => {
    native.calls.length = 0;
    const status = await requestPermission(messaging, { provisional: true });
    return [status, native.calls, await codeOf(() => requestPermission(messaging, { alarm: true } as never))];
  },
  refused: async () => {
    native.calls.length = 0;
    const codes = await Promise.all(
      [
        () => messaging.subscribe(""),
        () => messaging.subscribe("a/b"),
        () => messaging.unsubscribe("x".repeat(901)),
        () => messaging.setAPNSToken("xyz"),
        () => messaging.setAPNSToken("abc"),
        () => messaging.setAPNSToken("ab", "staging" as never),
        () => messaging.createChannel({ id: "", name: "n" }),
        () => messaging.createChannel({ id: "i", name: "n", importance: 9 }),
        () => messaging.setAutoInitEnabled("yes" as never),
        () => messaging.sendMessage({ data: {}, notification: null }),
      ].map(codeOf),
    );
    return [codes, native.calls];
  },
  defaults: async () => {
    native.calls.length = 0;
    await messaging.token();
    await messaging.requestPermission();
    await messaging.createChannel({ id: "i", name: "n" });
    await messaging.setForegroundNotificationPresentationOptions({ alert: true });
    await messaging.subscribe("a-Z_0.~%");
    await messaging.setAPNSToken("0aFF");
    return native.calls.map((call) => call.args);
  },
  badge: async () => {
    const shown = await messaging.setBadge(1);
    native.replies[`${NAME}setBadge`] = { applied: false };
    return [shown, await messaging.setBadge(1)];
  },
  supported: async () => [await isSupported(), await messaging.getIsHeadless(), await messaging.isNotificationDelegationEnabled(), AuthorizationStatus.EPHEMERAL],
};

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios(scenarios).then((result) => line.set(result));
