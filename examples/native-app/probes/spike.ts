import { platform } from "nsh";
import { FirebaseNative } from "nsh-firebase-native";

type Outcome = { value: unknown } | { code: string };

const PROJECT = "demo-nsh";
const SENDER = "123456789012";

const options = {
  apiKey: "AIzaSyFAKE-nsh-firebase-demo-0000000000",
  appId: `1:${SENDER}:${platform.os === "android" ? "android" : "ios"}:abc123def456`,
  projectId: PROJECT,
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
    configureIncomplete: await ask("firebase.core.configure", {
      options: { ...options, appId: undefined },
    }),
    configure: await ask("firebase.core.configure", { options }),
    configureAgain: await ask("firebase.core.configure", {
      options: { ...options, messagingSenderId: SENDER },
    }),
    configureOther: await ask("firebase.core.configure", {
      options: { ...options, projectId: "demo-other" },
    }),
    native: await ask("firebase.core.capabilities"),
    fid: await ask("firebase.installations.getId"),
    permission: await ask("firebase.messaging.permission"),
    crashed: await ask("firebase.crashlytics.didCrashDuringPreviousExecution"),
    appCheck: await ask("firebase.appCheck.getToken", { debug: true }),
    analytics: await ask("firebase.analytics.appInstanceId"),
  };
  stop();
  return result;
}
