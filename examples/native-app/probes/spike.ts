import { platform } from "nsh";
import { FirebaseNative } from "nsh-firebase-native";

type Outcome = { value: unknown } | { code: string };

const PROJECT = "demo-nsh";
const SENDER = "123456789012";

const options = {
  apiKey: "AIzaSyFAKE-nsh-firebase-demo-0000000000",
  appId: `1:${SENDER}:${platform.os === "android" ? "android" : "ios"}:abc123def456`,
  projectId: PROJECT,
  messagingSenderId: SENDER,
  storageBucket: `${PROJECT}.appspot.com`,
};

async function ask(name: string, args: object = {}): Promise<Outcome> {
  try {
    return { value: JSON.parse(await FirebaseNative.call(name, JSON.stringify(args))) };
  } catch (error) {
    return { code: (error as { code?: string }).code ?? String(error) };
  }
}

export async function probe() {
  const stop = FirebaseNative.listen(() => {});
  const beforeConfigure = await ask("firebase.installations.getId");
  const result = {
    os: platform.os,
    available: FirebaseNative.available(),
    capabilities: JSON.parse(FirebaseNative.capabilities()),
    beforeConfigure,
    configure: await ask("firebase.core.configure", { options }),
    native: await ask("firebase.core.capabilities"),
    fid: await ask("firebase.installations.getId"),
    permission: await ask("firebase.messaging.permission"),
    crashed: await ask("firebase.crashlytics.didCrashDuringPreviousExecution"),
    analytics: await ask("firebase.analytics.appInstanceId"),
  };
  stop();
  return result;
}
