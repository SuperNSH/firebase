import { type CallOptions, CODES, FirebaseError, isNativeSupported, log, nativeCall, type WireCalls } from "../../core";
import { type AuthCredential, GameCenterAuthCredential, OAuthCredential } from "../credentials";
import { authError } from "../error";
import { type AuthProvider, FederatedAuthProvider } from "../providers";
import type { KeyValueStore } from "../store";

type Args<Name extends keyof WireCalls> = WireCalls[Name]["args"];
type Answer<Name extends keyof WireCalls> = Promise<WireCalls[Name]["reply"]>;

export const SESSION_DEADLINE_MS = 300_000;

let runningSession: AbortController | null = null;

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

export async function openSession(
  args: Args<"firebase.auth.openSession">,
  options: CallOptions = {},
): Answer<"firebase.auth.openSession"> {
  runningSession?.abort();
  const session = new AbortController();
  runningSession = session;
  const abort = () => session.abort();
  if (options.signal?.aborted) abort();
  options.signal?.addEventListener("abort", abort);
  const asked = options.timeoutMs;
  const timeoutMs = asked !== undefined && asked > 0 ? asked : SESSION_DEADLINE_MS;
  try {
    return await nativeCall("firebase.auth.openSession", args, { timeoutMs, signal: session.signal });
  } finally {
    options.signal?.removeEventListener("abort", abort);
    if (runningSession === session) runningSession = null;
  }
}

export class SecureStore implements KeyValueStore {
  private memory: Map<string, string> | null = null;
  private accessGroup: string | undefined;

  async setAccessGroup(group: string | null): Promise<void> {
    if (this.memory !== null) throw new FirebaseError(CODES.unavailable, "sessions are only in memory here");
    const accessGroup = group ?? undefined;
    await nativeCall("firebase.auth.secureGet", { key: "nsh.firebase.auth.access-group", accessGroup });
    this.accessGroup = accessGroup;
  }

  get memoryOnly(): boolean {
    return this.memory !== null;
  }

  async get(key: string): Promise<string | null> {
    return this.kept(
      async () => (await nativeCall("firebase.auth.secureGet", { key, accessGroup: this.accessGroup })).value ?? null,
      (memory) => memory.get(key) ?? null,
    );
  }

  async set(key: string, value: string): Promise<void> {
    await this.kept(
      async () => {
        await nativeCall("firebase.auth.secureSet", { key, value, accessGroup: this.accessGroup });
      },
      (memory) => {
        memory.set(key, value);
      },
    );
  }

  async remove(key: string): Promise<void> {
    await this.kept(
      async () => {
        await nativeCall("firebase.auth.secureDelete", { key, accessGroup: this.accessGroup });
      },
      (memory) => {
        memory.delete(key);
      },
    );
  }

  private async kept<T>(secure: () => Promise<T>, inMemory: (memory: Map<string, string>) => T): Promise<T> {
    if (this.memory !== null) return inMemory(this.memory);
    try {
      return await secure();
    } catch (error) {
      if (!(error instanceof FirebaseError) || error.code !== CODES.unavailable) throw error;
      this.memory = new Map();
      log("warn", "auth", "no secure store here; the session is kept in memory only");
      return inMemory(this.memory);
    }
  }
}

function cannotShow(provider: AuthProvider): FirebaseError {
  return new FirebaseError(CODES.unavailable, `this build cannot show the ${provider.providerId} sign-in`);
}

async function serverClientId(provider: AuthProvider, call: keyof WireCalls): Promise<string> {
  if (!(await isNativeSupported(call))) throw cannotShow(provider);
  const id = provider instanceof FederatedAuthProvider ? provider.getCustomParameters().client_id : undefined;
  if (typeof id !== "string" || id === "") {
    throw authError("invalidArgument", `the ${provider.providerId} sign-in needs the client_id custom parameter`);
  }
  return id;
}

export async function nativeProviderCredential(provider: AuthProvider): Promise<AuthCredential> {
  const scopes = provider instanceof FederatedAuthProvider ? provider.getScopes() : [];
  switch (provider.providerId) {
    case "apple.com": {
      const reply = await appleSignIn(scopes.length > 0 ? { scopes } : {});
      const fullName = reply.fullName ? { givenName: reply.fullName } : undefined;
      return new OAuthCredential("apple.com", { idToken: reply.idToken, fullName });
    }
    case "gc.apple.com": {
      const reply = await gameCenterSignIn();
      return new GameCenterAuthCredential({
        playerId: reply.playerId,
        teamPlayerId: reply.teamPlayerId,
        gamePlayerId: reply.gamePlayerId,
        publicKeyUrl: reply.publicKeyUrl,
        signature: reply.signature,
        salt: reply.salt,
        timestamp: reply.timestamp,
        displayName: reply.displayName,
      });
    }
    case "google.com": {
      const reply = await googleSignIn({
        serverClientId: await serverClientId(provider, "firebase.auth.googleSignIn"),
      });
      return new OAuthCredential("google.com", { idToken: reply.idToken });
    }
    case "playgames.google.com": {
      const reply = await playGamesSignIn({
        serverClientId: await serverClientId(provider, "firebase.auth.playGames"),
      });
      return new OAuthCredential("playgames.google.com", { serverAuthCode: reply.serverAuthCode });
    }
    default:
      throw cannotShow(provider);
  }
}
