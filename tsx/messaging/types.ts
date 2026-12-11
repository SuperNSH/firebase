import type { FirebaseError, WireCalls, WireRemoteMessage } from "../core";

export type MessagingPermission = "default" | "granted" | "denied" | "unavailable";

export interface NotificationContent {
  id: string;
  title: string;
  body: string;
  silent?: boolean;
}

export type RemoteMessage = WireRemoteMessage;

export type RemoteMessageNotification = NonNullable<RemoteMessage["notification"]>;

export interface PressPayload {
  id: string;
  message?: RemoteMessage;
}

export interface TokenPayload {
  token: string;
}

export interface SendErrorEvent {
  messageId: string;
  error: FirebaseError;
}

export type MessagingEvent = "press" | "message" | "token";

export interface TokenOptions {
  senderId?: string;
}

export type IOSPermissions = WireCalls["firebase.messaging.requestPermission"]["args"];

export type APNSTokenType = WireCalls["firebase.messaging.setAPNSToken"]["args"]["type"];

export interface NotificationChannel {
  id: string;
  name: string;
  description?: string;
  importance?: number;
}

export interface ForegroundPresentationOptions {
  alert?: boolean;
  badge?: boolean;
  sound?: boolean;
}

export type BackgroundResult = WireCalls["firebase.messaging.backgroundDone"]["args"]["result"];

export type BackgroundMessageHandler = (message: RemoteMessage) => unknown;

export type OpenSettingsHandler = (message: RemoteMessage | null) => unknown;

export type NextOrObserver<T> = ((value: T) => void) | { next: (value: T) => void };

export const AuthorizationStatus = {
  NOT_DETERMINED: -1,
  DENIED: 0,
  AUTHORIZED: 1,
  PROVISIONAL: 2,
  EPHEMERAL: 3,
} as const;

export type AuthorizationStatus = (typeof AuthorizationStatus)[keyof typeof AuthorizationStatus];

export const NotificationAndroidPriority = {
  PRIORITY_MIN: -2,
  PRIORITY_LOW: -1,
  PRIORITY_DEFAULT: 0,
  PRIORITY_HIGH: 1,
  PRIORITY_MAX: 2,
} as const;

export type NotificationAndroidPriority =
  (typeof NotificationAndroidPriority)[keyof typeof NotificationAndroidPriority];

export const NotificationAndroidVisibility = {
  VISIBILITY_SECRET: -1,
  VISIBILITY_PRIVATE: 0,
  VISIBILITY_PUBLIC: 1,
} as const;

export type NotificationAndroidVisibility =
  (typeof NotificationAndroidVisibility)[keyof typeof NotificationAndroidVisibility];

export const MessagePriority = {
  PRIORITY_UNKNOWN: 0,
  PRIORITY_HIGH: 1,
  PRIORITY_NORMAL: 2,
} as const;

export type MessagePriority = (typeof MessagePriority)[keyof typeof MessagePriority];

export interface NotificationSettings {
  authorizationStatus: AuthorizationStatus;
  permission: MessagingPermission;
  settings: Record<string, string>;
}
