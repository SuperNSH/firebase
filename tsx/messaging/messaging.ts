import { platform } from "nsh";
import {
  CODES,
  FirebaseApp,
  FirebaseError,
  getApp,
  isNativeSupported,
  playServicesAvailability,
  WIRE_CODES,
  type FirebaseTier,
  type WireCalls,
} from "../core";
import { call, unavailable } from "./call";
import * as events from "./events";
import {
  AuthorizationStatus,
  type APNSTokenType,
  type BackgroundMessageHandler,
  type ForegroundPresentationOptions,
  type IOSPermissions,
  type MessagingEvent,
  type MessagingPermission,
  type NextOrObserver,
  type NotificationChannel,
  type NotificationContent,
  type NotificationSettings,
  type OpenSettingsHandler,
  type PressPayload,
  type RemoteMessage,
  type SendErrorEvent,
  type TokenOptions,
  type TokenPayload,
} from "./types";

type PermissionReply = WireCalls["firebase.messaging.permission"]["reply"];

const PERMISSIONS: readonly unknown[] = ["default", "granted", "denied", "unavailable"];
const PERMISSION_OPTIONS = [
  "alert",
  "announcement",
  "badge",
  "carPlay",
  "criticalAlert",
  "provisional",
  "sound",
  "providesAppNotificationSettings",
] as const;
const TOPIC = /^[a-zA-Z0-9\-_.~%/]+$/;
const HEX_BYTES = /^([0-9a-f]{2})+$/i;
const IMPORTANCE_DEFAULT = 4;
const IMPORTANCE_MAX = 5;

const STATUS_OF_PERMISSION: Record<Exclude<MessagingPermission, "unavailable">, AuthorizationStatus> = {
  default: AuthorizationStatus.NOT_DETERMINED,
  denied: AuthorizationStatus.DENIED,
  granted: AuthorizationStatus.AUTHORIZED,
};

const STATUSES: Record<NonNullable<PermissionReply["status"]>, AuthorizationStatus> = {
  notDetermined: AuthorizationStatus.NOT_DETERMINED,
  denied: AuthorizationStatus.DENIED,
  authorized: AuthorizationStatus.AUTHORIZED,
  provisional: AuthorizationStatus.PROVISIONAL,
  ephemeral: AuthorizationStatus.EPHEMERAL,
};

function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

function readPermission(name: string, reply: PermissionReply | null): MessagingPermission {
  const raw: unknown = reply?.permission;
  if (PERMISSIONS.includes(raw)) return raw as MessagingPermission;
  throw new FirebaseError(CODES.hostError, `\`${name}\` answered \`${String(raw)}\`, which is not a permission name`);
}

function readSettings(name: string, reply: PermissionReply | null): NotificationSettings {
  const permission = readPermission(name, reply);
  if (permission === "unavailable") throw unavailable();
  const status = reply?.status ? STATUSES[reply.status] : undefined;
  return {
    authorizationStatus: status ?? STATUS_OF_PERMISSION[permission],
    permission,
    settings: reply?.settings ?? {},
  };
}

function permissionOptions(options: IOSPermissions): IOSPermissions {
  for (const [key, value] of Object.entries(options)) {
    if (!(PERMISSION_OPTIONS as readonly string[]).includes(key)) {
      throw invalid(`messaging.requestPermission takes no option \`${key}\``);
    }
    if (typeof value !== "boolean") throw invalid(`messaging.requestPermission needs a boolean ${key}`);
  }
  return options;
}

function checkTopic(method: string, topic: string): void {
  if (typeof topic !== "string" || topic === "") throw invalid(`messaging.${method} needs a non-empty topic`);
  if (!TOPIC.test(topic)) {
    throw new FirebaseError(
      WIRE_CODES.messaging.invalidTopic,
      "a topic is 1 to 900 letters, digits and the characters - _ . ~ %",
    );
  }
}

function checkEnabled(method: string, enabled: boolean): void {
  if (typeof enabled !== "boolean") throw invalid(`messaging.${method} needs a boolean`);
}

function senderArgs(options: TokenOptions): { senderId?: string } {
  return options.senderId === undefined ? {} : { senderId: options.senderId };
}

function isListed(): Promise<boolean> {
  return isNativeSupported("firebase.messaging.token").then(() => true);
}

export class Messaging {
  constructor(private readonly source: FirebaseApp | FirebaseTier = getApp()) {}

  get app(): FirebaseApp {
    return this.source instanceof FirebaseApp ? this.source : getApp();
  }

  async isSupported(): Promise<boolean> {
    if (!(await isListed())) return false;
    if (platform.os !== "android") return true;
    return playServicesAvailability().then(
      ({ available }) => available,
      () => true,
    );
  }

  async permission(): Promise<MessagingPermission> {
    const name = "firebase.messaging.permission";
    return readPermission(name, await call(name, {}));
  }

  async getNotificationSettings(): Promise<NotificationSettings> {
    const name = "firebase.messaging.permission";
    return readSettings(name, await call(name, {}));
  }

  async hasPermission(): Promise<AuthorizationStatus> {
    return (await this.getNotificationSettings()).authorizationStatus;
  }

  async requestPermission(options: IOSPermissions = {}): Promise<MessagingPermission> {
    const name = "firebase.messaging.requestPermission";
    return readPermission(name, await call(name, permissionOptions(options)));
  }

  async requestNotificationSettings(options: IOSPermissions = {}): Promise<NotificationSettings> {
    const name = "firebase.messaging.requestPermission";
    return readSettings(name, await call(name, permissionOptions(options)));
  }

  async token(options: TokenOptions = {}): Promise<string> {
    const reply = await call("firebase.messaging.token", senderArgs(options));
    if (typeof reply?.token !== "string" || reply.token === "") {
      throw new FirebaseError(CODES.hostError, "`firebase.messaging.token` answered without a token");
    }
    return reply.token;
  }

  async deleteToken(options: TokenOptions = {}): Promise<void> {
    await call("firebase.messaging.deleteToken", senderArgs(options));
  }

  async register(): Promise<void> {
    await call("firebase.messaging.register", {});
  }

  async unregister(): Promise<void> {
    await call("firebase.messaging.unregister", {});
  }

  async isAutoInitEnabled(): Promise<boolean> {
    return (await call("firebase.messaging.isAutoInitEnabled", {})).enabled;
  }

  async setAutoInitEnabled(enabled: boolean): Promise<void> {
    checkEnabled("setAutoInitEnabled", enabled);
    await call("firebase.messaging.setAutoInitEnabled", { enabled });
  }

  async registerDeviceForRemoteMessages(): Promise<void> {
    await call("firebase.messaging.registerForRemoteMessages", {});
  }

  async unregisterDeviceForRemoteMessages(): Promise<void> {
    await call("firebase.messaging.unregisterForRemoteMessages", {});
  }

  async isDeviceRegisteredForRemoteMessages(): Promise<boolean> {
    return (await call("firebase.messaging.isRegisteredForRemoteMessages", {})).registered;
  }

  async getAPNSToken(): Promise<string | null> {
    if (platform.os === "android" && (await isListed())) return null;
    return (await call("firebase.messaging.getAPNSToken", {})).token ?? null;
  }

  async setAPNSToken(token: string, type: APNSTokenType = "unknown"): Promise<void> {
    if (typeof token !== "string" || !HEX_BYTES.test(token)) {
      throw invalid("messaging.setAPNSToken needs a token in hexadecimal");
    }
    if (!["prod", "sandbox", "unknown"].includes(type)) {
      throw invalid('messaging.setAPNSToken takes the type "prod", "sandbox" or "unknown"');
    }
    await call("firebase.messaging.setAPNSToken", { token, type });
  }

  async getInitialNotification(): Promise<RemoteMessage | null> {
    const { message } = await call("firebase.messaging.initialMessage", {});
    return message ? events.readMessage(message) : null;
  }

  getDidOpenSettingsForNotification(): Promise<boolean> {
    return events.takeSettingsOpened(() => call("firebase.messaging.permission", {}));
  }

  getIsHeadless(): Promise<boolean> {
    return Promise.resolve(false);
  }

  async setForegroundNotificationPresentationOptions({
    alert = false,
    badge = false,
    sound = false,
  }: ForegroundPresentationOptions = {}): Promise<void> {
    await call("firebase.messaging.setForegroundPresentation", { alert, badge, sound });
  }

  async createChannel({ id, name, description, importance = IMPORTANCE_DEFAULT }: NotificationChannel): Promise<void> {
    if (!id || !name) throw invalid("messaging.createChannel needs a non-empty id and name");
    if (!Number.isInteger(importance) || importance < 0 || importance > IMPORTANCE_MAX) {
      throw invalid(`messaging.createChannel needs an importance from 0 to ${IMPORTANCE_MAX}`);
    }
    await call("firebase.messaging.createChannel", {
      id,
      name,
      ...(description === undefined ? {} : { description }),
      importance,
    });
  }

  async show(content: NotificationContent): Promise<boolean> {
    if (
      typeof content?.id !== "string" ||
      content.id === "" ||
      typeof content.title !== "string" ||
      content.title === ""
    ) {
      throw invalid("messaging.show needs a non-empty id and title");
    }
    const reply: unknown = await call("firebase.messaging.show", {
      id: content.id,
      title: content.title,
      body: content.body,
      silent: content.silent ?? false,
    });
    return reply === true || (reply as { shown?: unknown } | null)?.shown === true;
  }

  async close(id: string): Promise<void> {
    if (typeof id !== "string" || id === "") throw invalid("messaging.close needs a non-empty id");
    await call("firebase.messaging.close", { id });
  }

  async setBadge(count: number): Promise<boolean> {
    if (typeof count !== "number" || !Number.isInteger(count) || count < 0) {
      throw invalid("messaging.setBadge needs a non-negative integer count");
    }
    const reply: { applied?: boolean } | null = await call("firebase.messaging.setBadge", { count });
    return reply?.applied !== false;
  }

  async subscribe(topic: string): Promise<void> {
    checkTopic("subscribe", topic);
    await call("firebase.messaging.subscribe", { topic });
  }

  async unsubscribe(topic: string): Promise<void> {
    checkTopic("unsubscribe", topic);
    await call("firebase.messaging.unsubscribe", { topic: `${topic}-` });
  }

  async isDeliveryMetricsExportToBigQueryEnabled(): Promise<boolean> {
    return (await call("firebase.messaging.isDeliveryMetricsExport", {})).enabled;
  }

  async setDeliveryMetricsExportToBigQuery(enabled: boolean): Promise<void> {
    checkEnabled("setDeliveryMetricsExportToBigQuery", enabled);
    await call("firebase.messaging.setDeliveryMetricsExport", { enabled });
  }

  async isNotificationDelegationEnabled(): Promise<boolean> {
    if (platform.os === "ios" && (await isListed())) return false;
    return (await call("firebase.messaging.isNotificationDelegation", {})).enabled;
  }

  async setNotificationDelegationEnabled(enabled: boolean): Promise<void> {
    checkEnabled("setNotificationDelegationEnabled", enabled);
    await call("firebase.messaging.setNotificationDelegation", { enabled });
  }

  async sendMessage(_message: RemoteMessage): Promise<never> {
    throw unavailable("Google shut down messages sent from an app to FCM, so sendMessage has no service");
  }

  on(event: "press", listener: (payload: PressPayload) => void): () => void;
  on(event: "message", listener: (payload: RemoteMessage) => void): () => void;
  on(event: "token", listener: (payload: TokenPayload) => void): () => void;
  on(event: MessagingEvent, listener: (payload: never) => void): () => void {
    switch (event) {
      case "press":
        return events.onPress(listener as (payload: PressPayload) => void);
      case "message":
        return events.onMessage(listener as (payload: RemoteMessage) => void);
      case "token":
        return events.onToken(listener as (payload: TokenPayload) => void);
      default:
        throw invalid(`messaging.on takes "press", "message" or "token", not \`${String(event)}\``);
    }
  }

  onMessage(listener: (message: RemoteMessage) => void): () => void {
    return events.onMessage(listener);
  }

  onNotificationOpenedApp(listener: (message: RemoteMessage) => void): () => void {
    return events.onPress(({ message }) => {
      if (message) listener(message);
    });
  }

  onTokenRefresh(listener: (token: string) => void): () => void {
    return events.onToken(({ token }) => listener(token));
  }

  onRegistered(nextOrObserver: NextOrObserver<string | null>): () => void {
    return events.onRegistered(nextOrObserver);
  }

  onUnregistered(nextOrObserver: NextOrObserver<void>): () => void {
    return events.onUnregistered(nextOrObserver);
  }

  onDeletedMessages(listener: () => void): () => void {
    return events.onDeletedMessages(listener);
  }

  onMessageSent(listener: (messageId: string) => void): () => void {
    return events.onMessageSent(listener);
  }

  onSendError(listener: (event: SendErrorEvent) => void): () => void {
    return events.onSendError(listener);
  }

  setBackgroundMessageHandler(handler: BackgroundMessageHandler): void {
    events.setBackgroundMessageHandler(handler);
  }

  setOpenSettingsForNotificationsHandler(handler: OpenSettingsHandler): void {
    events.setOpenSettingsForNotificationsHandler(handler);
  }
}

export function getMessaging(app: FirebaseApp = getApp()): Messaging {
  return new Messaging(app);
}
