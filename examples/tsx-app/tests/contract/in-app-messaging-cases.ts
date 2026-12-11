import { vectorArgs, type ContractCase } from "./runner.app";
import type { InAppMessaging } from "nsh-firebase/in-app-messaging";

const NAME = "firebase.inAppMessaging.";

export function inAppMessagingCases(inApp: InAppMessaging): ContractCase[] {
  const report = () =>
    vectorArgs<{ messageId: string; action: "impression"; detail: string }>(`${NAME}report`);
  return [
    { name: `${NAME}triggerEvent`, run: () => inApp.triggerEvent(vectorArgs<{ name: string }>(`${NAME}triggerEvent`).name) },
    { name: `${NAME}setSuppressed`, run: () => inApp.setSuppressed(true) },
    { name: `${NAME}setDataCollectionEnabled`, run: () => inApp.setDataCollectionEnabled(true) },
    { name: `${NAME}status`, run: () => inApp.status() },
    { name: `${NAME}setCustomDisplay`, run: () => inApp.setCustomDisplayEnabled(true) },
    { name: `${NAME}report`, run: () => inApp.report(report().messageId, report().action, report().detail) },
  ];
}
