import { authError } from "./error";
import { claimsOf, formEncode, textOf, type Reply } from "./wire";
import type { Credential } from "./user";

export interface AppleFullPersonName {
  namePrefix?: string | null;
  givenName?: string | null;
  middleName?: string | null;
  familyName?: string | null;
  nameSuffix?: string | null;
  nickname?: string | null;
}

export interface OAuthCredentialOptions {
  idToken?: string;
  accessToken?: string;
  rawNonce?: string;
  secret?: string;
  serverAuthCode?: string;
  pendingToken?: string;
  authorizationCode?: string;
  fullName?: AppleFullPersonName;
}

export interface GameCenterSignature {
  playerId: string;
  teamPlayerId?: string;
  gamePlayerId?: string;
  publicKeyUrl: string;
  signature: string;
  salt: string;
  timestamp: number;
  displayName?: string;
}

export interface Exchange {
  operation: string;
  body: Reply;
}

export type ExchangeMode = "signIn" | "link" | "reauthenticate" | "update";

const IDP_REQUEST_URI = "http://localhost";

function parseJSON(json: object | string): Reply | null {
  try {
    const parsed: unknown = typeof json === "string" ? JSON.parse(json) : json;
    return typeof parsed === "object" && parsed !== null ? (parsed as Reply) : null;
  } catch {
    return null;
  }
}

export abstract class AuthCredential {
  constructor(
    readonly providerId: string,
    readonly signInMethod: string,
  ) {}

  abstract exchange(mode: ExchangeMode, idToken: string | null): Exchange;

  toJSON(): object {
    return { ...this };
  }
}

function withIdToken(body: Reply, idToken: string | null): Reply {
  return { ...body, returnSecureToken: true, ...(idToken === null ? {} : { idToken }) };
}

export class IdpResponseCredential extends AuthCredential {
  constructor(
    providerId: string,
    readonly requestUri: string,
    readonly sessionId: string,
  ) {
    super(providerId, providerId);
  }

  exchange(mode: ExchangeMode, idToken: string | null): Exchange {
    const body = {
      requestUri: this.requestUri,
      sessionId: this.sessionId,
      returnIdpCredential: true,
      returnSecureToken: true,
      ...(mode === "reauthenticate" ? { autoCreate: false } : {}),
      ...(idToken === null ? {} : { idToken }),
    };
    return { operation: "accounts:signInWithIdp", body };
  }
}

export class EmailAuthCredential extends AuthCredential {
  constructor(
    signInMethod: "password" | "emailLink",
    readonly email: string,
    readonly password: string,
    readonly tenantId: string | null = null,
  ) {
    super("password", signInMethod);
  }

  exchange(mode: ExchangeMode, idToken: string | null): Exchange {
    const { email, password } = this;
    if (email.trim() === "") throw authError("invalidArgument", "email is empty");
    if (password.trim() === "") throw authError("invalidArgument", "password is empty");
    if (this.signInMethod === "emailLink") {
      return { operation: "accounts:signInWithEmailLink", body: withIdToken({ email, oobCode: password }, idToken) };
    }
    const operation = mode === "link" ? "accounts:signUp" : "accounts:signInWithPassword";
    return { operation, body: withIdToken({ email, password }, idToken) };
  }

  static fromJSON(json: object | string): EmailAuthCredential | null {
    const parsed = parseJSON(json);
    if (parsed === null) return null;
    const { email, password, signInMethod } = parsed;
    if (signInMethod !== "password" && signInMethod !== "emailLink") return null;
    if (typeof email !== "string" || typeof password !== "string") return null;
    return new EmailAuthCredential(signInMethod, email, password, textOf(parsed, "tenantId"));
  }
}

export class OAuthCredential extends AuthCredential {
  readonly idToken?: string;
  readonly accessToken?: string;
  readonly rawNonce?: string;
  readonly secret?: string;
  readonly serverAuthCode?: string;
  readonly pendingToken?: string;
  readonly authorizationCode?: string;
  readonly fullName?: AppleFullPersonName;

  constructor(providerId: string, options: OAuthCredentialOptions) {
    super(providerId, providerId);
    this.idToken = options.idToken;
    this.accessToken = options.accessToken;
    this.rawNonce = options.rawNonce;
    this.secret = options.secret;
    this.serverAuthCode = options.serverAuthCode;
    this.pendingToken = options.pendingToken;
    this.authorizationCode = options.authorizationCode;
    if (providerId === "apple.com" && appleName(options.fullName) !== null) this.fullName = options.fullName;
  }

  exchange(mode: ExchangeMode, idToken: string | null): Exchange {
    const proof = this.pendingToken ? { pendingToken: this.pendingToken } : { postBody: this.postBody() };
    const body = {
      ...proof,
      requestUri: IDP_REQUEST_URI,
      returnIdpCredential: true,
      ...(mode === "reauthenticate" ? { autoCreate: false } : {}),
    };
    return { operation: "accounts:signInWithIdp", body: withIdToken(body, idToken) };
  }

  static fromJSON(json: object | string): OAuthCredential | null {
    const parsed = parseJSON(json);
    if (parsed === null || typeof parsed.providerId !== "string") return null;
    const text = (name: string) => textOf(parsed, name) ?? undefined;
    return new OAuthCredential(parsed.providerId, {
      idToken: text("idToken"),
      accessToken: text("accessToken"),
      rawNonce: text("rawNonce") ?? text("nonce"),
      secret: text("secret"),
      serverAuthCode: text("serverAuthCode"),
      pendingToken: text("pendingToken"),
      authorizationCode: text("authorizationCode"),
      fullName: (parsed.fullName ?? undefined) as AppleFullPersonName | undefined,
    });
  }

  private postBody(): string {
    if (!this.idToken && !this.accessToken && !this.serverAuthCode) {
      throw authError("invalidCredential", `the ${this.providerId} credential holds no token`);
    }
    const name = appleName(this.fullName);
    const fields: [string, string | null | undefined][] = [
      ["id_token", this.idToken],
      ["access_token", this.accessToken],
      ["nonce", this.rawNonce],
      ["oauth_token_secret", this.secret],
      ["code", this.serverAuthCode],
      ["providerId", this.providerId],
      ["user", name === null ? null : JSON.stringify({ name })],
    ];
    return fields.flatMap(([key, value]) => (value ? [`${key}=${formEncode(value)}`] : [])).join("&");
  }
}

function appleName(name: AppleFullPersonName | undefined): { firstName: string; lastName: string } | null {
  const joined = (...parts: (string | null | undefined)[]) =>
    parts.flatMap((part) => (part?.trim() ? [part.trim()] : [])).join(" ");
  const firstName = joined(name?.namePrefix, name?.givenName, name?.middleName);
  const lastName = joined(name?.familyName, name?.nameSuffix);
  return firstName || lastName ? { firstName, lastName } : null;
}

export class PhoneAuthCredential extends AuthCredential {
  constructor(
    readonly verificationId: string,
    readonly verificationCode: string,
    readonly phoneNumber: string | null = null,
    readonly temporaryProof: string | null = null,
  ) {
    super("phone", "phone");
  }

  exchange(mode: ExchangeMode, idToken: string | null): Exchange {
    const operation = { reauthenticate: "REAUTH", update: "UPDATE", link: "LINK", signIn: null }[mode];
    const body = withIdToken({ ...this.proof(), ...(operation === null ? {} : { operation }) }, idToken);
    return { operation: "accounts:signInWithPhoneNumber", body };
  }

  proof(): Reply {
    if (this.temporaryProof !== null && this.phoneNumber !== null) {
      return { temporaryProof: this.temporaryProof, phoneNumber: this.phoneNumber };
    }
    if (this.verificationId === "") throw authError("missingVerificationId", "the verification id is empty");
    if (this.verificationCode === "") throw authError("missingVerificationCode", "the verification code is empty");
    return { sessionInfo: this.verificationId, code: this.verificationCode };
  }

  static fromJSON(json: object | string): PhoneAuthCredential | null {
    const parsed = parseJSON(json);
    if (parsed === null) return null;
    const verificationId = textOf(parsed, "verificationId");
    const verificationCode = textOf(parsed, "verificationCode");
    const phoneNumber = textOf(parsed, "phoneNumber");
    const temporaryProof = textOf(parsed, "temporaryProof");
    const proven = phoneNumber !== null && temporaryProof !== null;
    if (!proven && (verificationId === null || verificationCode === null)) return null;
    return new PhoneAuthCredential(verificationId ?? "", verificationCode ?? "", phoneNumber, temporaryProof);
  }
}

export class GameCenterAuthCredential extends AuthCredential {
  constructor(readonly signature: GameCenterSignature) {
    super("gc.apple.com", "gc.apple.com");
  }

  exchange(_mode: ExchangeMode, idToken: string | null): Exchange {
    const { timestamp, ...rest } = this.signature;
    const body = withIdToken({ ...rest, timestamp: String(timestamp) }, idToken);
    return { operation: "accounts:signInWithGameCenter", body };
  }
}

class CustomTokenCredential extends AuthCredential {
  private readonly token: string;

  constructor(token: string) {
    super("custom", "custom");
    this.token = token;
  }

  exchange(_mode: ExchangeMode, idToken: string | null): Exchange {
    return { operation: "accounts:signInWithCustomToken", body: withIdToken({ token: this.token }, idToken) };
  }
}

function providerOfIssuer(idToken: string): string {
  const issuer = textOf(claimsOf(idToken) ?? {}, "iss") ?? "";
  if (/^(https:\/\/)?accounts\.google\.com$/.test(issuer)) return "google.com";
  if (issuer === "https://appleid.apple.com") return "apple.com";
  if (/^https:\/\/(www\.)?facebook\.com$/.test(issuer)) return "facebook.com";
  throw authError("invalidCredential", "the ID token names no known provider; set the credential's providerId");
}

export function toAuthCredential(credential: AuthCredential | Credential): AuthCredential {
  if (credential instanceof AuthCredential) return credential;
  switch (credential.kind) {
    case "password":
      return new EmailAuthCredential("password", credential.email, credential.password);
    case "custom-token":
      if (credential.token.trim() === "") throw authError("invalidArgument", "token is empty");
      return new CustomTokenCredential(credential.token);
    case "id-token": {
      const { idToken, rawNonce } = credential;
      if (idToken.trim() === "") throw authError("invalidArgument", "idToken is empty");
      return new OAuthCredential(credential.providerId ?? providerOfIssuer(idToken), { idToken, rawNonce });
    }
  }
}
