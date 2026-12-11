import type { FirebaseApp } from "../core";
import type { MultiFactorInfo } from "./mfa";
import { claimsOf, listOf, textOf, type Reply } from "./wire";

export interface UserInfo {
  readonly providerId: string;
  readonly uid: string;
  readonly displayName: string | null;
  readonly email: string | null;
  readonly phoneNumber: string | null;
  readonly photoURL: string | null;
}

export interface UserMetadata {
  readonly creationTime?: string;
  readonly lastSignInTime?: string;
}

export interface UserProfile {
  displayName: string | null;
  photoURL: string | null;
  phoneNumber: string | null;
  emailVerified: boolean;
  tenantId: string | null;
  providerData: UserInfo[];
  metadata: UserMetadata;
  enrolledFactors: MultiFactorInfo[];
}

export interface AuthUser extends UserProfile {
  uid: string;
  email: string | null;
  isAnonymous: boolean;
  idToken: string;
  refreshToken: string;
  expiresAtMs: number;
  nextRefreshAtMs: number;
}

export type Credential =
  | { kind: "password"; email: string; password: string }
  | { kind: "custom-token"; token: string }
  | { kind: "id-token"; idToken: string; providerId?: string; rawNonce?: string };

export interface ParsedToken {
  exp?: string;
  sub?: string;
  auth_time?: string;
  iat?: string;
  firebase?: {
    sign_in_provider?: string;
    sign_in_second_factor?: string;
    identities?: Record<string, string>;
  };
  [key: string]: unknown;
}

export interface IdTokenResult {
  token: string;
  claims: ParsedToken;
  authTime: string;
  issuedAtTime: string;
  expirationTime: string;
  signInProvider: string | null;
  signInSecondFactor: string | null;
}

const NO_PROFILE: UserProfile = {
  displayName: null,
  photoURL: null,
  phoneNumber: null,
  emailVerified: false,
  tenantId: null,
  providerData: [],
  metadata: {},
  enrolledFactors: [],
};

export interface UserActions {
  readonly app: FirebaseApp;
  idTokenOf(user: User, forceRefresh: boolean): Promise<string>;
  reloadUser(user: User): Promise<void>;
  deleteUser(user: User): Promise<void>;
}

export class Session {
  constructor(public record: AuthUser) {}
}

export class User implements AuthUser {
  constructor(
    readonly auth: UserActions,
    readonly session: Session,
  ) {}

  get uid(): string {
    return this.session.record.uid;
  }

  get email(): string | null {
    return this.session.record.email;
  }

  get isAnonymous(): boolean {
    return this.session.record.isAnonymous;
  }

  get idToken(): string {
    return this.session.record.idToken;
  }

  get refreshToken(): string {
    return this.session.record.refreshToken;
  }

  get expiresAtMs(): number {
    return this.session.record.expiresAtMs;
  }

  get nextRefreshAtMs(): number {
    return this.session.record.nextRefreshAtMs;
  }

  get displayName(): string | null {
    return this.session.record.displayName;
  }

  get photoURL(): string | null {
    return this.session.record.photoURL;
  }

  get phoneNumber(): string | null {
    return this.session.record.phoneNumber;
  }

  get emailVerified(): boolean {
    return this.session.record.emailVerified;
  }

  get tenantId(): string | null {
    return this.session.record.tenantId;
  }

  get providerData(): UserInfo[] {
    return this.session.record.providerData;
  }

  get metadata(): UserMetadata {
    return this.session.record.metadata;
  }

  get enrolledFactors(): MultiFactorInfo[] {
    return this.session.record.enrolledFactors;
  }

  get multiFactor(): { enrolledFactors: MultiFactorInfo[] } {
    return { enrolledFactors: this.enrolledFactors };
  }

  get providerId(): string {
    return "firebase";
  }

  getIdToken(forceRefresh = false): Promise<string> {
    return this.auth.idTokenOf(this, forceRefresh);
  }

  async getIdTokenResult(forceRefresh = false): Promise<IdTokenResult> {
    return idTokenResult(await this.getIdToken(forceRefresh));
  }

  reload(): Promise<void> {
    return this.auth.reloadUser(this);
  }

  delete(): Promise<void> {
    return this.auth.deleteUser(this);
  }

  toJSON(): object {
    const { idToken: _, refreshToken: __, ...shown } = this.session.record;
    return { ...shown, appName: this.auth.app.name };
  }
}

export function isoTime(ms: unknown): string | undefined {
  const value = typeof ms === "string" ? Number(ms) : ms;
  if (typeof value !== "number" || !(Math.abs(value) <= 8.64e15)) return undefined;
  return new Date(value).toISOString();
}

export function idTokenResult(token: string): IdTokenResult {
  const claims = (claimsOf(token) ?? {}) as ParsedToken;
  const time = (name: "auth_time" | "iat" | "exp") => {
    const seconds = Number(claims[name]);
    return isoTime(Number.isFinite(seconds) ? seconds * 1000 : undefined) ?? "";
  };
  return {
    token,
    claims,
    authTime: time("auth_time"),
    issuedAtTime: time("iat"),
    expirationTime: time("exp"),
    signInProvider: claims.firebase?.sign_in_provider ?? null,
    signInSecondFactor: claims.firebase?.sign_in_second_factor ?? null,
  };
}

export function factorOf(info: Reply): MultiFactorInfo | null {
  const uid = textOf(info, "mfaEnrollmentId");
  if (uid === null) return null;
  const base = {
    uid,
    displayName: textOf(info, "displayName"),
    enrollmentTime: textOf(info, "enrolledAt") ?? "",
  };
  const phoneNumber = textOf(info, "phoneInfo");
  if (phoneNumber !== null) return { ...base, factorId: "phone", phoneNumber };
  return "totpInfo" in info ? { ...base, factorId: "totp" } : null;
}

export function factorsOf(infos: Reply[]): MultiFactorInfo[] {
  return infos.flatMap((info) => factorOf(info) ?? []);
}

export function profileFromToken(idToken: string): UserProfile & { email: string | null } {
  const claims = claimsOf(idToken) ?? {};
  const firebase = (typeof claims.firebase === "object" && claims.firebase !== null ? claims.firebase : {}) as Reply;
  return {
    ...NO_PROFILE,
    displayName: textOf(claims, "name"),
    photoURL: textOf(claims, "picture"),
    phoneNumber: textOf(claims, "phone_number"),
    email: textOf(claims, "email"),
    emailVerified: claims.email_verified === true,
    tenantId: textOf(firebase, "tenant"),
  };
}

export function withAccount(user: AuthUser, account: Reply): AuthUser {
  const providerData = listOf(account, "providerUserInfo")
    .filter((info) => textOf(info, "providerId") !== null)
    .map((info) => ({
      providerId: textOf(info, "providerId") as string,
      uid: textOf(info, "rawId") ?? "",
      displayName: textOf(info, "displayName"),
      email: textOf(info, "email"),
      phoneNumber: textOf(info, "phoneNumber"),
      photoURL: textOf(info, "photoUrl"),
    }));
  const hasPassword = textOf(account, "email") !== null && textOf(account, "passwordHash") !== null;
  return {
    ...user,
    email: textOf(account, "email"),
    isAnonymous: user.isAnonymous && !hasPassword && providerData.length === 0,
    displayName: textOf(account, "displayName"),
    photoURL: textOf(account, "photoUrl"),
    phoneNumber: textOf(account, "phoneNumber"),
    emailVerified: account.emailVerified === true,
    tenantId: textOf(account, "tenantId") ?? user.tenantId,
    providerData,
    metadata: { creationTime: isoTime(account.createdAt), lastSignInTime: isoTime(account.lastLoginAt) },
    enrolledFactors: factorsOf(listOf(account, "mfaInfo")),
  };
}
