import { UrlScheme } from "nsh";

import { type CallOptions, getApp, nativeCall, type WireCalls } from "../../core";
import { Auth, authOf } from "../auth";
import { type AuthCredential, IdpResponseCredential } from "../credentials";
import { authError } from "../error";
import { type AuthProvider, FederatedAuthProvider } from "../providers";
import { textOf } from "../wire";

type Recaptcha = WireCalls["firebase.auth.recaptcha"];

const CALLBACK_PATH = "/__/nsh-firebase/callback";

export function recaptcha(args: Recaptcha["args"], options?: CallOptions): Promise<Recaptcha["reply"]> {
  return nativeCall("firebase.auth.recaptcha", args, options);
}

function callbackUrl(page: string | null): string | null {
  const origin = page === null ? null : /^(https?:\/\/[^/?#]+)/i.exec(page)?.[1];
  return origin ? `${origin}${CALLBACK_PATH}` : null;
}

export async function webProviderCredential(provider: AuthProvider, auth?: Auth): Promise<AuthCredential> {
  const continueUri = callbackUrl(UrlScheme.url());
  if (continueUri === null) {
    throw authError("missingContinueUri", "the page has no address for the sign-in window to return to");
  }
  const federated = provider instanceof FederatedAuthProvider;
  const scopes = federated ? provider.getScopes() : [];
  const customParameter = federated ? provider.getCustomParameters() : {};
  const app = auth ? auth.app : getApp();
  const reply = await (auth ?? authOf(app) ?? new Auth(app)).post("accounts:createAuthUri", {
    providerId: provider.providerId,
    continueUri,
    ...(scopes.length > 0 ? { oauthScope: scopes.join(",") } : {}),
    ...(Object.keys(customParameter).length > 0 ? { customParameter } : {}),
  });
  const authUri = textOf(reply, "authUri");
  const sessionId = textOf(reply, "sessionId");
  if (authUri === null || sessionId === null) throw authError("invalidResponse", "the reply has no usable authUri");
  const { url } = await nativeCall("firebase.auth.openSession", { url: authUri, callbackScheme: continueUri });
  return new IdpResponseCredential(provider.providerId, url, sessionId);
}
