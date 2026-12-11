import { CODES, FirebaseError, nativeCall, toFirebaseError, type WireCalls } from "../core";

export const NEEDS_NATIVE_TIER =
  "Firebase Messaging needs the native tier: iOS/Android host with firebase.messaging.* handlers";

type MessagingCall = Extract<keyof WireCalls, `firebase.messaging.${string}`>;

export function unavailable(message = NEEDS_NATIVE_TIER): FirebaseError {
  return new FirebaseError(CODES.unavailable, message, "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM");
}

export async function call<N extends MessagingCall>(
  name: N,
  args: WireCalls[N]["args"],
): Promise<WireCalls[N]["reply"]> {
  try {
    return await nativeCall(name, args);
  } catch (error) {
    const mapped = toFirebaseError(error);
    throw mapped.code === CODES.unavailable ? unavailable() : mapped;
  }
}
