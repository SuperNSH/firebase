import {
  authBaseUrl,
  type CallOptions,
  CODES,
  FirebaseError,
  isNativeSupported,
  knownCapabilities,
  log,
  nativeCall,
  type WireCalls,
} from "../../core";
import { WIRE_TIMEOUTS } from "../../core/wire.gen";
import type { Auth } from "../auth";
import {
  type AppleFullPersonName,
  type AuthCredential,
  GameCenterAuthCredential,
  IdpResponseCredential,
  OAuthCredential,
} from "../credentials";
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
  const timeoutMs = Math.max(args.timeoutMs ?? 0, WIRE_TIMEOUTS["firebase.auth.verifyPhone"] ?? 0);
  return nativeCall("firebase.auth.verifyPhone", args, { timeoutMs, ...options });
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

export function providerSignIn(
  args: Args<"firebase.auth.providerSignIn">,
  options: CallOptions = {},
): Answer<"firebase.auth.providerSignIn"> {
  return inSession("firebase.auth.providerSignIn", args, options);
}

export function openSession(
  args: Args<"firebase.auth.openSession">,
  options: CallOptions = {},
): Answer<"firebase.auth.openSession"> {
  return inSession("firebase.auth.openSession", args, options);
}

async function inSession<Name extends "firebase.auth.openSession" | "firebase.auth.providerSignIn">(
  name: Name,
  args: Args<Name>,
  options: CallOptions = {},
): Answer<Name> {
  runningSession?.abort();
  const session = new AbortController();
  runningSession = session;
  const abort = () => session.abort();
  if (options.signal?.aborted) abort();
  options.signal?.addEventListener("abort", abort);
  const asked = options.timeoutMs;
  const timeoutMs = asked !== undefined && asked > 0 ? asked : SESSION_DEADLINE_MS;
  try {
    return await nativeCall(name, args, { timeoutMs, signal: session.signal });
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

const NEVER_IN_A_BROWSER = new Set(["apple.com", "facebook.com", "gc.apple.com", "playgames.google.com"]);

async function signsInThroughBrowser(providerId: string): Promise<boolean> {
  if (NEVER_IN_A_BROWSER.has(providerId)) return false;
  if (providerId === "google.com" && (await isNativeSupported("firebase.auth.googleSignIn"))) return false;
  return isNativeSupported("firebase.auth.providerSignIn");
}

function notSupported(provider: AuthProvider): FirebaseError {
  return new FirebaseError(
    CODES.unavailable,
    `${provider.providerId} sign-in is not supported here: Firebase's sign-in page does not serve it to native apps`,
  );
}

async function browserProviderCredential(auth: Auth, provider: AuthProvider): Promise<AuthCredential> {
  const federated = provider instanceof FederatedAuthProvider;
  const scopes = federated ? provider.getScopes() : [];
  const customParameters = federated ? provider.getCustomParameters() : {};
  const { apiKey, appId, projectId } = auth.app.options;
  const emulator = /^http:\/\/([^/?#]+:\d+)\/?$/.exec(authBaseUrl(auth.app.options) ?? "")?.[1];
  const reply = await providerSignIn({
    providerId: provider.providerId,
    apiKey,
    appId,
    authDomain: auth.customAuthDomain ?? `${projectId}.firebaseapp.com`,
    bundleId: knownCapabilities()?.applicationId ?? undefined,
    scopes: scopes.length > 0 ? scopes : undefined,
    customParameters: Object.keys(customParameters).length > 0 ? customParameters : undefined,
    tenantId: auth.tenantId ?? undefined,
    languageCode: auth.languageCode ?? undefined,
    emulator,
  });
  return new IdpResponseCredential(provider.providerId, reply.requestUri, reply.sessionId);
}

function appleNonce(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function appleFullName(reply: WireCalls["firebase.auth.appleSignIn"]["reply"]): AppleFullPersonName | undefined {
  const { namePrefix, givenName, middleName, familyName, nameSuffix, nickname } = reply;
  const parts = { namePrefix, givenName, middleName, familyName, nameSuffix, nickname };
  if (Object.values(parts).some(Boolean)) return parts;
  return reply.fullName ? { givenName: reply.fullName } : undefined;
}

export async function nativeProviderCredential(auth: Auth, provider: AuthProvider): Promise<AuthCredential> {
  if (await signsInThroughBrowser(provider.providerId)) return browserProviderCredential(auth, provider);
  const scopes = provider instanceof FederatedAuthProvider ? provider.getScopes() : [];
  switch (provider.providerId) {
    case "apple.com": {
      if (!(await isNativeSupported("firebase.auth.appleSignIn"))) throw notSupported(provider);
      const rawNonce = appleNonce();
      const reply = await appleSignIn({ nonce: rawNonce, ...(scopes.length > 0 ? { scopes } : {}) });
      return new OAuthCredential("apple.com", {
        idToken: reply.idToken,
        rawNonce,
        authorizationCode: reply.authorizationCode ?? undefined,
        fullName: appleFullName(reply),
      });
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
    case "facebook.com":
      throw notSupported(provider);
    default:
      throw cannotShow(provider);
  }
}
