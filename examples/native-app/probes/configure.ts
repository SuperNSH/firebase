import { platform } from "nsh";
import { FirebaseNative } from "nsh-firebase-native";
import { ask } from "./call";

const PROJECT = "demo-nsh";
const SENDER = "123456789012";

const options = {
  apiKey: "AIzaSyFAKE-nsh-firebase-demo-0000000000",
  appId: `1:${SENDER}:${platform.os === "android" ? "android" : "ios"}:abc123def456`,
  projectId: PROJECT,
  storageBucket: `${PROJECT}.appspot.com`,
};

export async function configure() {
  return {
    os: platform.os,
    available: FirebaseNative.available(),
    capabilities: JSON.parse(FirebaseNative.capabilities()),
    beforeConfigure: await ask("firebase.installations.getId", {}),
    configureIncomplete: await ask("firebase.core.configure", {
      options: { ...options, appId: undefined as unknown as string },
    }),
    configure: await ask("firebase.core.configure", { options }),
    configureAgain: await ask("firebase.core.configure", { options: { ...options, messagingSenderId: SENDER } }),
    configureOther: await ask("firebase.core.configure", { options: { ...options, projectId: "demo-other" } }),
    configured: JSON.parse(FirebaseNative.capabilities()).configured as boolean,
    native: await ask("firebase.core.capabilities", {}),
    fid: await ask("firebase.installations.getId", {}),
    permission: await ask("firebase.messaging.permission", {}),
    crashed: await ask("firebase.crashlytics.didCrashDuringPreviousExecution", {}),
    analytics: await ask("firebase.analytics.appInstanceId", {}),
  };
}
