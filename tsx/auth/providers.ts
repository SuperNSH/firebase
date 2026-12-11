import type { UserCredential } from "./auth";
import {
  type AppleFullPersonName,
  EmailAuthCredential,
  GameCenterAuthCredential,
  type GameCenterSignature,
  OAuthCredential,
  type OAuthCredentialOptions,
} from "./credentials";
import { ActionCodeURL } from "./action";
import { authError } from "./error";
import { credentialOf } from "./failure";

export type CustomParameters = Record<string, string>;

export interface AuthProvider {
  readonly providerId: string;
}

export class FederatedAuthProvider implements AuthProvider {
  private scopes: string[] = [];
  private customParameters: CustomParameters = {};

  constructor(readonly providerId: string) {}

  get PROVIDER_ID(): string {
    return this.providerId;
  }

  addScope(scope: string): this {
    if (!this.scopes.includes(scope)) this.scopes.push(scope);
    return this;
  }

  getScopes(): string[] {
    return [...this.scopes];
  }

  setCustomParameters(parameters: CustomParameters): this {
    this.customParameters = { ...parameters };
    return this;
  }

  getCustomParameters(): CustomParameters {
    return { ...this.customParameters };
  }

  static credentialFromResult(result: UserCredential): OAuthCredential | null {
    return credentialFromResult(result);
  }

  static credentialFromError(error: unknown): OAuthCredential | null {
    return credentialFromError(error);
  }
}

function credentialFromResult(result: UserCredential): OAuthCredential | null {
  return result.credential instanceof OAuthCredential ? result.credential : null;
}

function credentialFromError(error: unknown): OAuthCredential | null {
  const credential = credentialOf(error);
  return credential instanceof OAuthCredential ? credential : null;
}

export class OAuthProvider extends FederatedAuthProvider {
  credential(options: OAuthCredentialOptions): OAuthCredential {
    return new OAuthCredential(this.providerId, options);
  }

  static credentialFromJSON(json: object | string): OAuthCredential | null {
    return OAuthCredential.fromJSON(json);
  }
}

export class SAMLAuthProvider extends FederatedAuthProvider {
  constructor(providerId: string) {
    if (!providerId.startsWith("saml.")) throw authError("invalidProviderId", "a SAML provider id starts with saml.");
    super(providerId);
  }
}

export class AppleAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "apple.com";
  static readonly APPLE_SIGN_IN_METHOD = "apple.com";

  constructor() {
    super("apple.com");
  }

  static credential(idToken: string, rawNonce?: string, fullName?: AppleFullPersonName): OAuthCredential {
    return new OAuthCredential("apple.com", { idToken, rawNonce, fullName });
  }
}

export class FacebookAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "facebook.com";
  static readonly FACEBOOK_SIGN_IN_METHOD = "facebook.com";

  constructor() {
    super("facebook.com");
  }

  static credential(token: string, rawNonce?: string): OAuthCredential {
    return new OAuthCredential("facebook.com", rawNonce ? { idToken: token, rawNonce } : { accessToken: token });
  }
}

export class GithubAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "github.com";
  static readonly GITHUB_SIGN_IN_METHOD = "github.com";

  constructor() {
    super("github.com");
  }

  static credential(accessToken: string): OAuthCredential {
    return new OAuthCredential("github.com", { accessToken });
  }
}

export class GoogleAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "google.com";
  static readonly GOOGLE_SIGN_IN_METHOD = "google.com";

  constructor() {
    super("google.com");
  }

  static credential(idToken?: string | null, accessToken?: string | null): OAuthCredential {
    return new OAuthCredential("google.com", {
      idToken: idToken ?? undefined,
      accessToken: accessToken ?? undefined,
    });
  }
}

export class TwitterAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "twitter.com";
  static readonly TWITTER_SIGN_IN_METHOD = "twitter.com";

  constructor() {
    super("twitter.com");
  }

  static credential(token: string, secret: string): OAuthCredential {
    return new OAuthCredential("twitter.com", { accessToken: token, secret });
  }
}

export class MicrosoftAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "microsoft.com";

  constructor() {
    super("microsoft.com");
  }
}

export class YahooAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "yahoo.com";

  constructor() {
    super("yahoo.com");
  }

  static credential(accessToken: string): OAuthCredential {
    return new OAuthCredential("yahoo.com", { accessToken });
  }
}

export class PlayGamesAuthProvider extends FederatedAuthProvider {
  static readonly PROVIDER_ID = "playgames.google.com";

  constructor() {
    super("playgames.google.com");
  }

  static credential(serverAuthCode: string): OAuthCredential {
    return new OAuthCredential("playgames.google.com", { serverAuthCode });
  }
}

export class GameCenterAuthProvider implements AuthProvider {
  static readonly PROVIDER_ID = "gc.apple.com";
  readonly providerId = "gc.apple.com";

  static credential(signature: GameCenterSignature): GameCenterAuthCredential {
    return new GameCenterAuthCredential(signature);
  }
}

export class OIDCAuthProvider {
  static readonly PROVIDER_ID = "oidc.";

  static credential(oidcSuffix: string, idToken: string, accessToken?: string): OAuthCredential {
    return new OAuthCredential(`oidc.${oidcSuffix}`, { idToken, accessToken });
  }
}

export class EmailAuthProvider implements AuthProvider {
  static readonly PROVIDER_ID = "password";
  static readonly EMAIL_PASSWORD_SIGN_IN_METHOD = "password";
  static readonly EMAIL_LINK_SIGN_IN_METHOD = "emailLink";
  readonly providerId = "password";

  static credential(email: string, password: string): EmailAuthCredential {
    return new EmailAuthCredential("password", email, password);
  }

  static credentialWithLink(email: string, emailLink: string): EmailAuthCredential {
    const link = ActionCodeURL.parseLink(emailLink);
    if (link === null) throw authError("invalidArgument", "that is not an email sign-in link");
    return new EmailAuthCredential("emailLink", email, link.code, link.tenantId);
  }
}
