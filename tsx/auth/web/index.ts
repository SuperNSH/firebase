import { type CallOptions, CODES, FirebaseError, nativeCall, type WireCalls } from "../../core";
import type { AuthCredential } from "../credentials";
import type { AuthProvider } from "../providers";

type Recaptcha = WireCalls["firebase.auth.recaptcha"];

export function recaptcha(args: Recaptcha["args"], options?: CallOptions): Promise<Recaptcha["reply"]> {
  return nativeCall("firebase.auth.recaptcha", args, options);
}

export async function webProviderCredential(provider: AuthProvider): Promise<AuthCredential> {
  throw new FirebaseError(CODES.unavailable, `this page cannot show the ${provider.providerId} sign-in`);
}
