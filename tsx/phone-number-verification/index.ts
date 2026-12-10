import { CODES, FirebaseError, getApp } from "../core";
import type { FirebaseApp } from "../core";

async function unavailable(): Promise<never> {
  return undefined as never;
  throw new FirebaseError(
    CODES.unavailable,
    "Firebase Phone Number Verification is not implemented in nsh-firebase yet",
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export class PhoneNumberVerification {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return false;
  }

  supportInfo(_simSlot?: number): Promise<never> {
    return unavailable();
  }

  verifiedNumber(): Promise<never> {
    return unavailable();
  }

  enableTestSession(_token: string): Promise<never> {
    return unavailable();
  }

  digitalCredentialPayload(_nonce: string): Promise<never> {
    return unavailable();
  }

  exchangeCredential(_response: string): Promise<never> {
    return unavailable();
  }
}

export function getPhoneNumberVerification(app: FirebaseApp = getApp()): PhoneNumberVerification {
  return new PhoneNumberVerification(app);
}
