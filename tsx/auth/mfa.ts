import { openUrl } from "nsh";

import type { Auth, UserCredential } from "./auth";
import { FactorId } from "./constants";
import type { PhoneAuthCredential } from "./credentials";
import { authError } from "./error";
import { isoTime, type AuthUser } from "./user";
import { formEncode, textOf, type Reply } from "./wire";

interface FactorBase {
  readonly uid: string;
  readonly displayName: string | null;
  readonly enrollmentTime: string;
}

export interface PhoneMultiFactorInfo extends FactorBase {
  readonly factorId: "phone";
  readonly phoneNumber: string;
}

export interface TotpMultiFactorInfo extends FactorBase {
  readonly factorId: "totp";
}

export type MultiFactorInfo = PhoneMultiFactorInfo | TotpMultiFactorInfo;

export class MultiFactorSession {
  private constructor(
    readonly auth: Auth,
    readonly user: AuthUser | null,
    private readonly pendingCredential: string | null,
  ) {}

  static forEnrollment(auth: Auth, user: AuthUser): MultiFactorSession {
    return new MultiFactorSession(auth, user, null);
  }

  static forSignIn(auth: Auth, pendingCredential: string): MultiFactorSession {
    return new MultiFactorSession(auth, null, pendingCredential);
  }

  enrolling(): AuthUser {
    if (this.user === null) throw authError("invalidMultiFactorSession", "this session signs in; it cannot enroll");
    return this.user;
  }

  signingIn(): string {
    if (this.pendingCredential === null) {
      throw authError("invalidMultiFactorSession", "this session enrolls; it cannot sign in");
    }
    return this.pendingCredential;
  }

  toJSON(): object {
    return { type: this.user === null ? "signin" : "enroll" };
  }
}

export interface MultiFactorAssertion {
  readonly factorId: "phone" | "totp";
  enroll(session: MultiFactorSession, displayName: string | null): Promise<Reply>;
  signIn(session: MultiFactorSession): Promise<Reply>;
}

export class MultiFactorResolver {
  readonly session: MultiFactorSession;

  constructor(
    auth: Auth,
    readonly hints: MultiFactorInfo[],
    pendingCredential: string,
    private readonly finish: (tokens: Reply) => Promise<UserCredential>,
  ) {
    this.session = MultiFactorSession.forSignIn(auth, pendingCredential);
  }

  async resolveSignIn(assertion: MultiFactorAssertion): Promise<UserCredential> {
    const reply = await assertion.signIn(this.session);
    return this.finish({ ...reply, mfaPendingCredential: null });
  }
}

export class MultiFactorUser {
  constructor(
    private readonly auth: Auth,
    private readonly user: AuthUser,
  ) {}

  get enrolledFactors(): MultiFactorInfo[] {
    return this.user.enrolledFactors;
  }

  async getSession(): Promise<MultiFactorSession> {
    return MultiFactorSession.forEnrollment(this.auth, this.user);
  }

  async enroll(assertion: MultiFactorAssertion, displayName: string | null = null): Promise<void> {
    const session = MultiFactorSession.forEnrollment(this.auth, this.user);
    await this.auth.takeTokens(this.user, await assertion.enroll(session, displayName));
  }

  async unenroll(factor: MultiFactorInfo | string): Promise<void> {
    const mfaEnrollmentId = typeof factor === "string" ? factor : factor.uid;
    const reply = await this.auth.userPost(this.user, "accounts/mfaEnrollment:withdraw", { mfaEnrollmentId }, "v2");
    await this.auth.takeTokens(this.user, reply);
  }
}

class PhoneMultiFactorAssertion implements MultiFactorAssertion {
  readonly factorId = FactorId.PHONE;

  constructor(private readonly credential: PhoneAuthCredential) {}

  enroll(session: MultiFactorSession, displayName: string | null): Promise<Reply> {
    return session.auth.userPost(
      session.enrolling(),
      "accounts/mfaEnrollment:finalize",
      { phoneVerificationInfo: this.credential.proof(), ...(displayName === null ? {} : { displayName }) },
      "v2",
    );
  }

  signIn(session: MultiFactorSession): Promise<Reply> {
    return session.auth.post(
      "accounts/mfaSignIn:finalize",
      { mfaPendingCredential: session.signingIn(), phoneVerificationInfo: this.credential.proof() },
      "v2",
    );
  }
}

export class PhoneMultiFactorGenerator {
  static readonly FACTOR_ID = FactorId.PHONE;

  static assertion(credential: PhoneAuthCredential): MultiFactorAssertion {
    return new PhoneMultiFactorAssertion(credential);
  }
}

class TotpMultiFactorAssertion implements MultiFactorAssertion {
  readonly factorId = FactorId.TOTP;

  constructor(
    private readonly verificationCode: string,
    private readonly secret: TotpSecret | null,
    private readonly enrollmentId: string | null,
  ) {}

  async enroll(session: MultiFactorSession, displayName: string | null): Promise<Reply> {
    if (this.secret === null) throw authError("missingMultiFactorInfo", "this assertion signs in; it cannot enroll");
    const totpVerificationInfo = { sessionInfo: this.secret.sessionInfo, verificationCode: this.verificationCode };
    return session.auth.userPost(
      session.enrolling(),
      "accounts/mfaEnrollment:finalize",
      { totpVerificationInfo, ...(displayName === null ? {} : { displayName }) },
      "v2",
    );
  }

  async signIn(session: MultiFactorSession): Promise<Reply> {
    if (this.enrollmentId === null) {
      throw authError("missingMultiFactorInfo", "this assertion enrolls; it cannot sign in");
    }
    return session.auth.post(
      "accounts/mfaSignIn:finalize",
      {
        mfaPendingCredential: session.signingIn(),
        mfaEnrollmentId: this.enrollmentId,
        totpVerificationInfo: { verificationCode: this.verificationCode },
      },
      "v2",
    );
  }
}

export class TotpMultiFactorGenerator {
  static readonly FACTOR_ID = FactorId.TOTP;

  static async generateSecret(session: MultiFactorSession): Promise<TotpSecret> {
    const body = { totpEnrollmentInfo: {} };
    const reply = await session.auth.userPost(session.enrolling(), "accounts/mfaEnrollment:start", body, "v2");
    const info = (typeof reply.totpSessionInfo === "object" ? (reply.totpSessionInfo ?? {}) : {}) as Reply;
    const secretKey = textOf(info, "sharedSecretKey");
    const sessionInfo = textOf(info, "sessionInfo");
    if (secretKey === null || sessionInfo === null) {
      throw authError("invalidResponse", "the reply has no usable totpSessionInfo");
    }
    return new TotpSecret(session, secretKey, sessionInfo, {
      hashingAlgorithm: textOf(info, "hashingAlgorithm") ?? "SHA1",
      codeLength: Number(info.verificationCodeLength ?? 6),
      codeIntervalSeconds: Number(info.periodSec ?? 30),
      enrollmentCompletionDeadline: isoTime(Date.parse(textOf(info, "finalizeEnrollmentTime") ?? "")) ?? "",
    });
  }

  static assertionForEnrollment(secret: TotpSecret, verificationCode: string): MultiFactorAssertion {
    return new TotpMultiFactorAssertion(verificationCode, secret, null);
  }

  static assertionForSignIn(enrollmentId: string, verificationCode: string): MultiFactorAssertion {
    return new TotpMultiFactorAssertion(verificationCode, null, enrollmentId);
  }
}

export class TotpSecret {
  readonly hashingAlgorithm: string;
  readonly codeLength: number;
  readonly codeIntervalSeconds: number;
  readonly enrollmentCompletionDeadline: string;

  constructor(
    private readonly session: MultiFactorSession,
    readonly secretKey: string,
    readonly sessionInfo: string,
    shape: {
      hashingAlgorithm: string;
      codeLength: number;
      codeIntervalSeconds: number;
      enrollmentCompletionDeadline: string;
    },
  ) {
    this.hashingAlgorithm = shape.hashingAlgorithm;
    this.codeLength = shape.codeLength;
    this.codeIntervalSeconds = shape.codeIntervalSeconds;
    this.enrollmentCompletionDeadline = shape.enrollmentCompletionDeadline;
  }

  generateQrCodeUrl(accountName?: string, issuer?: string): string {
    const account = formEncode(accountName || this.session.user?.email || "unknownuser");
    const app = formEncode(issuer || this.session.auth.name);
    return (
      `otpauth://totp/${app}:${account}?secret=${formEncode(this.secretKey)}&issuer=${app}` +
      `&algorithm=${formEncode(this.hashingAlgorithm)}&digits=${this.codeLength}&period=${this.codeIntervalSeconds}`
    );
  }

  async openInOtpApp(qrCodeUrl: string): Promise<boolean> {
    return (await openUrl(qrCodeUrl)).opened;
  }
}
