import { vectorArgs, type ContractCase } from "./runner.app";
import type { Messaging } from "nsh-firebase/messaging";

const NAME = "firebase.messaging.";

export function messagingCases(messaging: Messaging): ContractCase[] {
  const topic = () => vectorArgs<{ topic: string }>(`${NAME}subscribe`).topic;
  const cases: Record<string, () => Promise<unknown>> = {
    createChannel: () => messaging.createChannel(vectorArgs(`${NAME}createChannel`)),
    token: () => messaging.token(vectorArgs(`${NAME}token`)),
    deleteToken: () => messaging.deleteToken(vectorArgs(`${NAME}deleteToken`)),
    permission: () => messaging.getNotificationSettings(),
    requestPermission: () => messaging.requestNotificationSettings(vectorArgs(`${NAME}requestPermission`)),
    registerForRemoteMessages: () => messaging.registerDeviceForRemoteMessages(),
    unregisterForRemoteMessages: () => messaging.unregisterDeviceForRemoteMessages(),
    isRegisteredForRemoteMessages: () => messaging.isDeviceRegisteredForRemoteMessages(),
    getAPNSToken: () => messaging.getAPNSToken(),
    setAPNSToken: () => messaging.setAPNSToken("0aff", "prod"),
    initialMessage: () => messaging.getInitialNotification(),
    setForegroundPresentation: () =>
      messaging.setForegroundNotificationPresentationOptions(vectorArgs(`${NAME}setForegroundPresentation`)),
    subscribe: () => messaging.subscribe(topic()),
    unsubscribe: () => messaging.unsubscribe(topic()),
    isAutoInitEnabled: () => messaging.isAutoInitEnabled(),
    setAutoInitEnabled: () => messaging.setAutoInitEnabled(true),
    register: () => messaging.register(),
    unregister: () => messaging.unregister(),
    setDeliveryMetricsExport: () => messaging.setDeliveryMetricsExportToBigQuery(true),
    isDeliveryMetricsExport: () => messaging.isDeliveryMetricsExportToBigQueryEnabled(),
    setNotificationDelegation: () => messaging.setNotificationDelegationEnabled(true),
    isNotificationDelegation: () => messaging.isNotificationDelegationEnabled(),
    show: () => messaging.show(vectorArgs(`${NAME}show`)),
    close: () => messaging.close(vectorArgs<{ id: string }>(`${NAME}close`).id),
    setBadge: () => messaging.setBadge(vectorArgs<{ count: number }>(`${NAME}setBadge`).count),
  };
  return Object.entries(cases).map(([method, run]) => ({ name: NAME + method, run }));
}
