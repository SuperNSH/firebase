import { CODES, FirebaseError, getApp } from "../core";
import type { FirebaseApp } from "../core";

async function unavailable(): Promise<never> {
  return undefined as never;
  throw new FirebaseError(
    CODES.unavailable,
    "Firebase App Distribution is not implemented in nsh-firebase yet",
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export class AppDistribution {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return false;
  }

  isTesterSignedIn(): Promise<never> {
    return unavailable();
  }

  signInTester(): Promise<never> {
    return unavailable();
  }

  signOutTester(): Promise<never> {
    return unavailable();
  }

  checkForUpdate(): Promise<never> {
    return unavailable();
  }
}

export function getAppDistribution(app: FirebaseApp = getApp()): AppDistribution {
  return new AppDistribution(app);
}
