import { CODES, FirebaseError, getApp } from "../core";
import type { FirebaseApp } from "../core";

async function unavailable(): Promise<never> {
  return undefined as never;
  throw new FirebaseError(
    CODES.unavailable,
    "Firebase In-App Messaging is not implemented in nsh-firebase yet",
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export class InAppMessaging {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return false;
  }

  triggerEvent(_eventId: string): Promise<never> {
    return unavailable();
  }

  setSuppressed(_suppressed: boolean): Promise<never> {
    return unavailable();
  }

  setDataCollectionEnabled(_enabled: boolean): Promise<never> {
    return unavailable();
  }
}

export function getInAppMessaging(app: FirebaseApp = getApp()): InAppMessaging {
  return new InAppMessaging(app);
}
