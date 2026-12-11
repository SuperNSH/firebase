import { expect, test } from "nsh/test";
import { demoOptions, initializeApp } from "nsh-firebase";
import { getAI, getGenerativeModel } from "nsh-firebase/ai";
import { getAppDistribution } from "nsh-firebase/app-distribution";
import { getDataConnect } from "nsh-firebase/data-connect";
import { getInAppMessaging } from "nsh-firebase/in-app-messaging";
import { getPhoneNumberVerification } from "nsh-firebase/phone-number-verification";
import { outcomeOf } from "./outcome";

const app = initializeApp(demoOptions(), "skeletons");
const distribution = getAppDistribution(app);
const connect = getDataConnect({ connector: "c", location: "l", service: "s" }, app);
const inApp = getInAppMessaging(app);
const phone = getPhoneNumberVerification(app);

const calls: Record<string, () => Promise<unknown>> = {
  "ai.generateContent": () => getGenerativeModel(getAI(app), { model: "m" }).generateContent("p"),
  "appDistribution.isTesterSignedIn": () => distribution.isTesterSignedIn(),
  "appDistribution.signInTester": () => distribution.signInTester(),
  "appDistribution.signOutTester": () => distribution.signOutTester(),
  "appDistribution.checkForUpdate": () => distribution.checkForUpdate(),
  "dataConnect.executeQuery": () => connect.executeQuery("q"),
  "dataConnect.executeMutation": () => connect.executeMutation("m"),
  "inAppMessaging.triggerEvent": () => inApp.triggerEvent("e"),
  "inAppMessaging.setSuppressed": () => inApp.setSuppressed(true),
  "inAppMessaging.setDataCollectionEnabled": () => inApp.setDataCollectionEnabled(true),
  "phone.supportInfo": () => phone.supportInfo(),
  "phone.verifiedNumber": () => phone.verifiedNumber(),
  "phone.enableTestSession": () => phone.enableTestSession("t"),
  "phone.digitalCredentialPayload": () => phone.digitalCredentialPayload("n"),
  "phone.exchangeCredential": () => phone.exchangeCredential("r"),
};

for (const [name, call] of Object.entries(calls)) {
  test(`${name} fails as unavailable`, async () => {
    expect(await outcomeOf(call)).toBe("core/unavailable");
  });
}

test("no skeleton says it is supported", () => {
  expect([distribution, inApp, phone].map((product) => product.isSupported())).toEqual([false, false, false]);
});
