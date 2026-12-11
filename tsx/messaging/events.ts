import { FirebaseError, log, nativeOn, nativePost } from "../core";
import type {
  BackgroundMessageHandler,
  BackgroundResult,
  NextOrObserver,
  OpenSettingsHandler,
  PressPayload,
  RemoteMessage,
  SendErrorEvent,
  TokenPayload,
} from "./types";

type Unsubscribe = () => void;

const BACKGROUND_RESULTS: readonly unknown[] = ["newData", "noData", "failed"];

let stopBackground: Unsubscribe = () => {};
let registeredId: string | null = null;
let endedId: string | null = null;
let watchingRegistration = false;
let watchingSettings = false;
let settingsOpened = false;
let settingsHandler: OpenSettingsHandler | null = null;
let settingsWaiting: (RemoteMessage | null)[] = [];

function dataText(value: unknown): string {
  return typeof value === "object" && value !== null ? JSON.stringify(value) : String(value);
}

function readData(data: unknown): Record<string, string> {
  if (typeof data !== "object" || data === null || Array.isArray(data)) return {};
  return Object.fromEntries(Object.entries(data).map(([key, value]) => [key, dataText(value)]));
}

export function readMessage(raw: unknown): RemoteMessage | null {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    log("warn", "firebase", "a message arrived in another shape");
    return null;
  }
  const message = raw as Partial<RemoteMessage>;
  return { ...message, data: readData(message.data), notification: message.notification ?? null };
}

export function onMessage(listener: (message: RemoteMessage) => void): Unsubscribe {
  return nativeOn("firebase.messaging.message", (raw) => {
    const message = readMessage(raw);
    if (message) listener(message);
  });
}

export function onPress(listener: (payload: PressPayload) => void): Unsubscribe {
  return nativeOn("firebase.messaging.press", (payload) => {
    const message = payload.message ? readMessage(payload.message) : null;
    listener(message ? { ...payload, message } : payload);
  });
}

export function onToken(listener: (payload: TokenPayload) => void): Unsubscribe {
  return nativeOn("firebase.messaging.tokenRefreshed", (payload) => {
    if (payload.token) listener(payload);
  });
}

export function onDeletedMessages(listener: () => void): Unsubscribe {
  return nativeOn("firebase.messaging.deletedMessages", () => listener());
}

export function onMessageSent(listener: (messageId: string) => void): Unsubscribe {
  return nativeOn("firebase.messaging.messageSent", ({ messageId }) => listener(messageId));
}

export function onSendError(listener: (event: SendErrorEvent) => void): Unsubscribe {
  return nativeOn("firebase.messaging.sendError", ({ messageId, code }) =>
    listener({ messageId, error: new FirebaseError(code, "the message was not sent") }),
  );
}

function nextOf<T>(nextOrObserver: NextOrObserver<T>): (value: T) => void {
  return typeof nextOrObserver === "function" ? nextOrObserver : (value) => nextOrObserver.next(value);
}

function watchRegistration(): void {
  if (watchingRegistration) return;
  watchingRegistration = true;
  nativeOn("firebase.messaging.registered", ({ token }) => {
    registeredId = token ?? null;
  });
  nativeOn("firebase.messaging.unregistered", () => {
    endedId = registeredId;
    registeredId = null;
  });
}

export function onRegistered(nextOrObserver: NextOrObserver<string | null>): Unsubscribe {
  const next = nextOf(nextOrObserver);
  watchRegistration();
  let listening = true;
  const off = nativeOn("firebase.messaging.registered", ({ token }) => next(token ?? null));
  const known = registeredId;
  if (known !== null) {
    queueMicrotask(() => {
      if (listening) next(known);
    });
  }
  return () => {
    listening = false;
    off();
  };
}

export function onUnregistered(nextOrObserver: NextOrObserver<string | null>): Unsubscribe {
  const next = nextOf(nextOrObserver);
  watchRegistration();
  return nativeOn("firebase.messaging.unregistered", () => next(endedId));
}

async function runInBackground(handler: BackgroundMessageHandler, message: RemoteMessage | null): Promise<BackgroundResult> {
  if (!message) return "failed";
  try {
    const result = await handler(message);
    return BACKGROUND_RESULTS.includes(result) ? (result as BackgroundResult) : "newData";
  } catch {
    log("error", "firebase", "the background message handler failed");
    return "failed";
  }
}

export function setBackgroundMessageHandler(handler: BackgroundMessageHandler): void {
  stopBackground();
  stopBackground = nativeOn("firebase.messaging.backgroundMessage", ({ id, message }) => {
    void runInBackground(handler, readMessage(message)).then((result) =>
      nativePost("firebase.messaging.backgroundDone", { id, result }),
    );
  });
}

function watchSettings(): void {
  if (watchingSettings) return;
  watchingSettings = true;
  nativeOn("firebase.messaging.openSettings", ({ message: raw }) => {
    settingsOpened = true;
    const message = raw ? readMessage(raw) : null;
    if (settingsHandler) settingsHandler(message);
    else settingsWaiting = [message];
  });
}

export function setOpenSettingsForNotificationsHandler(handler: OpenSettingsHandler): void {
  settingsHandler = handler;
  const waiting = settingsWaiting;
  settingsWaiting = [];
  watchSettings();
  for (const message of waiting) queueMicrotask(() => settingsHandler?.(message));
}

export async function takeSettingsOpened(settled: () => Promise<unknown>): Promise<boolean> {
  watchSettings();
  await settled();
  const opened = settingsOpened;
  settingsOpened = false;
  return opened;
}
