import { FirebaseNative } from "nsh-firebase-native";
import { analytics } from "./analytics";
import { appCheck } from "./app-check";
import { appDistribution } from "./app-distribution";
import { auth } from "./auth";
import { authNative } from "./auth-native";
import { askAll } from "./call";
import { configure } from "./configure";
import { core } from "./core";
import { crashlytics } from "./crashlytics";
import { extras } from "./extras";
import { files } from "./files";
import { firestore } from "./firestore";
import { functions } from "./functions";
import { inAppMessaging } from "./in-app-messaging";
import { installations } from "./installations";
import { messaging } from "./messaging";
import { perf } from "./perf";
import { phoneNumberVerification } from "./phone-number-verification";
import { push } from "./push";
import { remoteConfig } from "./remote-config";
import { secure } from "./secure";
import { storage } from "./storage";
import { stream } from "./stream";

export async function probe(report: (part: object) => void): Promise<object> {
  const stop = FirebaseNative.listen(() => {});
  const configured = await configure();
  report(configured);
  const reportAs = async (key: string, work: Promise<unknown>) => report({ [key]: await work });
  const reportCalls = async (product: string, work: Promise<unknown>) =>
    report({ calls: { [product]: await work } });
  await Promise.all([
    reportCalls("analytics", askAll(analytics)),
    reportCalls("appCheck", askAll(appCheck)),
    reportCalls("appDistribution", askAll(appDistribution)),
    reportCalls("auth", askAll(auth)),
    reportCalls("core", askAll(core)),
    reportCalls("crashlytics", askAll(crashlytics)),
    reportCalls("firestore", askAll(firestore)),
    reportCalls("functions", askAll(functions)),
    reportCalls("inAppMessaging", askAll(inAppMessaging)),
    reportCalls("installations", askAll(installations)),
    reportCalls("messaging", askAll(messaging)),
    reportCalls("perf", askAll(perf)),
    reportCalls("phoneNumberVerification", askAll(phoneNumberVerification)),
    reportCalls("remote-config", askAll(remoteConfig)),
    reportCalls("storage", askAll(storage)),
    reportAs("authNative", authNative()),
    reportAs("extras", extras()),
    reportAs("files", files()),
    reportAs("push", push()),
    reportAs("secure", secure()),
    reportAs("stream", stream()),
  ]);
  stop();
  return { os: configured.os };
}
