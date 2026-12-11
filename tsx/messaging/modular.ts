import { getMessaging, type Messaging } from "./messaging";
import type {
  APNSTokenType,
  AuthorizationStatus,
  BackgroundMessageHandler,
  IOSPermissions,
  NextOrObserver,
  OpenSettingsHandler,
  RemoteMessage,
  SendErrorEvent,
  TokenOptions,
} from "./types";

export function isSupported(messaging: Messaging = getMessaging()): Promise<boolean> {
  return messaging.isSupported();
}

export async function requestPermission(messaging: Messaging, options?: IOSPermissions): Promise<AuthorizationStatus> {
  return (await messaging.requestNotificationSettings(options)).authorizationStatus;
}

export function deleteToken(messaging: Messaging, options?: TokenOptions): Promise<void> {
  return messaging.deleteToken(options);
}

export function getToken(messaging: Messaging, options?: TokenOptions): Promise<string> {
  return messaging.token(options);
}

export function register(messaging: Messaging): Promise<void> {
  return messaging.register();
}

export function unregister(messaging: Messaging): Promise<void> {
  return messaging.unregister();
}

export function onMessage(messaging: Messaging, listener: (message: RemoteMessage) => void): () => void {
  return messaging.onMessage(listener);
}

export function onNotificationOpenedApp(messaging: Messaging, listener: (message: RemoteMessage) => void): () => void {
  return messaging.onNotificationOpenedApp(listener);
}

export function onTokenRefresh(messaging: Messaging, listener: (token: string) => void): () => void {
  return messaging.onTokenRefresh(listener);
}

export function onRegistered(messaging: Messaging, nextOrObserver: NextOrObserver<string | null>): () => void {
  return messaging.onRegistered(nextOrObserver);
}

export function onUnregistered(messaging: Messaging, nextOrObserver: NextOrObserver<string | null>): () => void {
  return messaging.onUnregistered(nextOrObserver);
}

export function onDeletedMessages(messaging: Messaging, listener: () => void): () => void {
  return messaging.onDeletedMessages(listener);
}

export function onMessageSent(messaging: Messaging, listener: (messageId: string) => void): () => void {
  return messaging.onMessageSent(listener);
}

export function onSendError(messaging: Messaging, listener: (event: SendErrorEvent) => void): () => void {
  return messaging.onSendError(listener);
}

export function isAutoInitEnabled(messaging: Messaging): Promise<boolean> {
  return messaging.isAutoInitEnabled();
}

export function setAutoInitEnabled(messaging: Messaging, enabled: boolean): Promise<void> {
  return messaging.setAutoInitEnabled(enabled);
}

export function getInitialNotification(messaging: Messaging): Promise<RemoteMessage | null> {
  return messaging.getInitialNotification();
}

export function getDidOpenSettingsForNotification(messaging: Messaging): Promise<boolean> {
  return messaging.getDidOpenSettingsForNotification();
}

export function getIsHeadless(messaging: Messaging): Promise<boolean> {
  return messaging.getIsHeadless();
}

export function registerDeviceForRemoteMessages(messaging: Messaging): Promise<void> {
  return messaging.registerDeviceForRemoteMessages();
}

export function isDeviceRegisteredForRemoteMessages(messaging: Messaging): Promise<boolean> {
  return messaging.isDeviceRegisteredForRemoteMessages();
}

export function unregisterDeviceForRemoteMessages(messaging: Messaging): Promise<void> {
  return messaging.unregisterDeviceForRemoteMessages();
}

export function getAPNSToken(messaging: Messaging): Promise<string | null> {
  return messaging.getAPNSToken();
}

export function setAPNSToken(messaging: Messaging, token: string, type?: APNSTokenType): Promise<void> {
  return messaging.setAPNSToken(token, type);
}

export function hasPermission(messaging: Messaging): Promise<AuthorizationStatus> {
  return messaging.hasPermission();
}

export function setBackgroundMessageHandler(messaging: Messaging, handler: BackgroundMessageHandler): void {
  messaging.setBackgroundMessageHandler(handler);
}

export function setOpenSettingsForNotificationsHandler(messaging: Messaging, handler: OpenSettingsHandler): void {
  messaging.setOpenSettingsForNotificationsHandler(handler);
}

export function sendMessage(messaging: Messaging, message: RemoteMessage): Promise<void> {
  return messaging.sendMessage(message);
}

export function subscribeToTopic(messaging: Messaging, topic: string): Promise<void> {
  return messaging.subscribe(topic);
}

export function unsubscribeFromTopic(messaging: Messaging, topic: string): Promise<void> {
  return messaging.unsubscribe(topic);
}

export function isDeliveryMetricsExportToBigQueryEnabled(messaging: Messaging): Promise<boolean> {
  return messaging.isDeliveryMetricsExportToBigQueryEnabled();
}

export function experimentalSetDeliveryMetricsExportedToBigQueryEnabled(messaging: Messaging, enabled: boolean): Promise<void> {
  return messaging.setDeliveryMetricsExportToBigQuery(enabled);
}

export function isNotificationDelegationEnabled(messaging: Messaging): Promise<boolean> {
  return messaging.isNotificationDelegationEnabled();
}

export function setNotificationDelegationEnabled(messaging: Messaging, enabled: boolean): Promise<void> {
  return messaging.setNotificationDelegationEnabled(enabled);
}
