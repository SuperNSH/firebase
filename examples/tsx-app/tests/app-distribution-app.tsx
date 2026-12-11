import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { checkForUpdate, getAppDistribution, isTesterSignedIn } from "nsh-firebase/app-distribution";
import { callReplies, fakeNative, runScenarios } from "./messaging-fake";

const CHECK = "firebase.appDistribution.checkForUpdate";

initializeApp(demoOptions());
const native = fakeNative(["appDistribution"]);
const distribution = getAppDistribution();

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios({
  replies: async () => {
    const found: unknown[] = [distribution.isSupported(), await isTesterSignedIn(distribution)];
    for (const reply of callReplies(CHECK)) {
      native.replies[CHECK] = reply;
      found.push(await checkForUpdate(distribution));
    }
    native.replies[CHECK] = { release: { displayVersion: "2", buildVersion: "7", downloadURL: "u", isExpired: false } };
    return [...found, (await checkForUpdate(distribution))?.releaseNotes];
  },
}).then((result) => line.set(result));
