import { type CallOptions, CODES, FirebaseError, nativeCall, type WireCalls } from "../../core";
import type { AuthCredential } from "../credentials";
import type { AuthProvider } from "../providers";
import type { KeyValueStore } from "../store";

type Args<Name extends keyof WireCalls> = WireCalls[Name]["args"];
type Answer<Name extends keyof WireCalls> = Promise<WireCalls[Name]["reply"]>;

export function verifyPhone(
  args: Args<"firebase.auth.verifyPhone">,
  options?: CallOptions,
): Answer<"firebase.auth.verifyPhone"> {
  return nativeCall("firebase.auth.verifyPhone", args, options);
}

export function appleSignIn(
  args: Args<"firebase.auth.appleSignIn"> = {},
  options?: CallOptions,
): Answer<"firebase.auth.appleSignIn"> {
  return nativeCall("firebase.auth.appleSignIn", args, options);
}

export function googleSignIn(
  args: Args<"firebase.auth.googleSignIn">,
  options?: CallOptions,
): Answer<"firebase.auth.googleSignIn"> {
  return nativeCall("firebase.auth.googleSignIn", args, options);
}

export function gameCenterSignIn(options?: CallOptions): Answer<"firebase.auth.gameCenter"> {
  return nativeCall("firebase.auth.gameCenter", {}, options);
}

export function playGamesSignIn(
  args: Args<"firebase.auth.playGames">,
  options?: CallOptions,
): Answer<"firebase.auth.playGames"> {
  return nativeCall("firebase.auth.playGames", args, options);
}

export function openSession(
  args: Args<"firebase.auth.openSession">,
  options?: CallOptions,
): Answer<"firebase.auth.openSession"> {
  return nativeCall("firebase.auth.openSession", args, options);
}

export class SecureStore implements KeyValueStore {
  async get(key: string): Promise<string | null> {
    return (await nativeCall("firebase.auth.secureGet", { key })).value;
  }

  async set(key: string, value: string): Promise<void> {
    await nativeCall("firebase.auth.secureSet", { key, value });
  }

  async remove(key: string): Promise<void> {
    await nativeCall("firebase.auth.secureDelete", { key });
  }
}

export async function nativeProviderCredential(provider: AuthProvider): Promise<AuthCredential> {
  throw new FirebaseError(CODES.unavailable, `this build cannot show the ${provider.providerId} sign-in`);
}
