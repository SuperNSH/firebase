import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getAppDistribution } from "nsh-firebase/app-distribution";
import { getInAppMessaging } from "nsh-firebase/in-app-messaging";
import { getMessaging } from "nsh-firebase/messaging";
import { getPhoneNumberVerification } from "nsh-firebase/phone-number-verification";
import { appDistributionCases } from "./contract/app-distribution-cases";
import { inAppMessagingCases } from "./contract/in-app-messaging-cases";
import { messagingCases } from "./contract/messaging-cases";
import { phoneNumberVerificationCases } from "./contract/phone-number-verification-cases";
import { codeOf, runScenarios } from "./messaging-fake";

initializeApp(demoOptions());
const messaging = getMessaging();
const inApp = getInAppMessaging();
const distribution = getAppDistribution();
const phone = getPhoneNumberVerification();
const ignore = () => {};

const subscriptions: (() => unknown)[] = [
  () => messaging.on("press", ignore)(),
  () => messaging.on("message", ignore)(),
  () => messaging.on("token", ignore)(),
  () => messaging.onMessage(ignore)(),
  () => messaging.onNotificationOpenedApp(ignore)(),
  () => messaging.onTokenRefresh(ignore)(),
  () => messaging.onRegistered(ignore)(),
  () => messaging.onUnregistered({ next: ignore })(),
  () => messaging.onDeletedMessages(ignore)(),
  () => messaging.onMessageSent(ignore)(),
  () => messaging.onSendError(ignore)(),
  () => messaging.setBackgroundMessageHandler(ignore),
  () => messaging.setBackgroundMessageHandler(ignore),
  () => messaging.setOpenSettingsForNotificationsHandler(ignore),
  () => inApp.onMessageClicked(ignore)(),
  () => inApp.onMessageDismissed(ignore)(),
  () => inApp.onMessageDisplay(ignore)(),
  () => inApp.onMessageDisplayError(ignore)(),
  () => inApp.onMessageImpression(ignore)(),
];

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios({
  calls: async () => {
    const codes: Record<string, string> = {};
    const cases = [
      ...messagingCases(messaging),
      ...inAppMessagingCases(inApp),
      ...appDistributionCases(distribution),
      ...phoneNumberVerificationCases(phone),
    ];
    for (const { name, run } of cases) codes[name] = await codeOf(run);
    return codes;
  },
  subscriptions: () => Promise.all(subscriptions.map(codeOf)),
  supported: async () => [
    await messaging.isSupported(),
    inApp.isSupported(),
    distribution.isSupported(),
    phone.isSupported(),
  ],
}).then((result) => line.set(result));
