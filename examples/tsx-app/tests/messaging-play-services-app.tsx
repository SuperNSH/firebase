import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getMessaging } from "nsh-firebase/messaging";
import { fakeNative, runScenarios } from "./messaging-fake";

initializeApp(demoOptions());
const native = fakeNative(["messaging"]);
const messaging = getMessaging();

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios({
  android: async () => {
    const found = await messaging.isSupported();
    native.replies["firebase.core.playServices"] = { status: 1, available: false, resolvable: true };
    return [found, await messaging.isSupported(), await messaging.getAPNSToken(), await messaging.isNotificationDelegationEnabled()];
  },
}).then((result) => line.set(result));
