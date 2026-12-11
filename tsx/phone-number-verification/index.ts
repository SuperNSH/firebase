import {
  CODES,
  FirebaseError,
  getApp,
  knownCapabilities,
  nativeCall,
  WIRE_CODES,
  type FirebaseApp,
  type WireCalls,
} from "../core";

const codes = WIRE_CODES.phoneNumberVerification;

export const PnvErrorCode = {
  CARRIER_NOT_SUPPORTED: codes.carrierNotSupported,
  INVALID_DIGITAL_CREDENTIAL_RESPONSE: codes.invalidDigitalCredentialResponse,
  INTEGRITY_CHECK_FAILED: codes.integrityCheckFailed,
  PREFLIGHT_CHECK_FAILED: codes.preflightCheckFailed,
  UNSUPPORTED_OPERATION: codes.unsupportedOperation,
  CREDENTIAL_MANAGER_ERROR: codes.credentialManagerError,
  INVALID_TEST_NUMBER_ID: codes.invalidTestNumberId,
  TEST_SESSION_ALREADY_ENABLED: codes.testSessionAlreadyEnabled,
  ACTIVITY_CONTEXT_REQUIRED: codes.activityContextRequired,
  UNKNOWN: codes.unknown,
} as const;

export type PnvErrorCode = (typeof PnvErrorCode)[keyof typeof PnvErrorCode];

export type VerificationSupportStatus =
  | "CAPABILITY_STATUS_UNSPECIFIED"
  | "CAPABLE"
  | "INCAPABLE_DUE_TO_CARRIER_UNSUPPORTED"
  | "INCAPABLE_DUE_TO_ANDROID_VERSION"
  | "INCAPABLE_DUE_TO_SIM_STATE";

export interface VerificationSupportResult {
  isSupported: boolean;
  simSlot: number;
  carrierId: string;
  reason: VerificationSupportStatus;
}

type WireNumber = WireCalls["firebase.phoneNumberVerification.verifiedNumber"]["reply"];
type EpochMilliseconds = number;

export interface VerifiedPhoneNumberTokenResult {
  phoneNumber: string;
  token: string;
  expirationTimestamp: EpochMilliseconds;
  issuedAtTimestamp: EpochMilliseconds;
  nonce: string | null;
  claims: Record<string, unknown> | null;
}

function verified(reply: WireNumber): VerifiedPhoneNumberTokenResult {
  return {
    ...reply,
    nonce: reply.nonce ?? null,
    claims: (reply.claims ?? null) as Record<string, unknown> | null,
  };
}

function checkText(method: string, value: string): void {
  if (typeof value !== "string" || value === "") {
    throw new FirebaseError(CODES.invalidArgument, `phoneNumberVerification.${method} needs a non-empty string`);
  }
}

export async function getVerificationSupportInfo(simSlot?: number): Promise<VerificationSupportResult[]> {
  if (simSlot !== undefined && (!Number.isInteger(simSlot) || simSlot < 0)) {
    throw new FirebaseError(CODES.invalidArgument, "a SIM slot is a non-negative integer");
  }
  const args = simSlot === undefined ? {} : { simSlot };
  const { results } = await nativeCall("firebase.phoneNumberVerification.supportInfo", args);
  return results as VerificationSupportResult[];
}

export async function getVerifiedPhoneNumber(): Promise<VerifiedPhoneNumberTokenResult> {
  return verified(await nativeCall("firebase.phoneNumberVerification.verifiedNumber", {}));
}

export async function enableTestSession(token: string): Promise<void> {
  checkText("enableTestSession", token);
  await nativeCall("firebase.phoneNumberVerification.enableTestSession", { token });
}

export async function getDigitalCredentialPayload(nonce: string): Promise<string> {
  checkText("getDigitalCredentialPayload", nonce);
  return (await nativeCall("firebase.phoneNumberVerification.digitalCredentialPayload", { nonce })).payload;
}

export async function exchangeCredentialResponseForPhoneNumber(
  response: string,
): Promise<VerifiedPhoneNumberTokenResult> {
  checkText("exchangeCredentialResponseForPhoneNumber", response);
  return verified(await nativeCall("firebase.phoneNumberVerification.exchangeCredential", { response }));
}

export class PhoneNumberVerification {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return knownCapabilities()?.products.includes("phoneNumberVerification") ?? false;
  }

  supportInfo(simSlot?: number): Promise<VerificationSupportResult[]> {
    return getVerificationSupportInfo(simSlot);
  }

  verifiedNumber(): Promise<VerifiedPhoneNumberTokenResult> {
    return getVerifiedPhoneNumber();
  }

  enableTestSession(token: string): Promise<void> {
    return enableTestSession(token);
  }

  digitalCredentialPayload(nonce: string): Promise<string> {
    return getDigitalCredentialPayload(nonce);
  }

  exchangeCredential(response: string): Promise<VerifiedPhoneNumberTokenResult> {
    return exchangeCredentialResponseForPhoneNumber(response);
  }
}

export function getPhoneNumberVerification(app: FirebaseApp = getApp()): PhoneNumberVerification {
  return new PhoneNumberVerification(app);
}
