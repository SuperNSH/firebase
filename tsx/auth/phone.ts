import { platform } from "nsh";

import { type FirebaseError, nativeOn, toFirebaseError } from "../core";
import type { Auth, UserCredential } from "./auth";
import { PhoneAuthState } from "./constants";
import { PhoneAuthCredential } from "./credentials";
import { authError } from "./error";
import { credentialOf } from "./failure";
import { type MultiFactorInfo, MultiFactorSession } from "./mfa";
import { verifyPhone } from "./native";
import { textOf, type Reply } from "./wire";

const AUTO_RETRIEVAL_SECONDS = 20;

export interface ApplicationVerifier {
  readonly type: string;
  verify(): Promise<string>;
}

export interface ConfirmationResult {
  readonly verificationId: string;
  confirm(verificationCode: string): Promise<UserCredential>;
}

export interface PhoneSingleFactorInfoOptions {
  phoneNumber: string;
}

export interface PhoneMultiFactorEnrollInfoOptions {
  phoneNumber: string;
  session: MultiFactorSession;
}

export interface PhoneMultiFactorSignInInfoOptions {
  multiFactorHint?: MultiFactorInfo;
  multiFactorUid?: string;
  session: MultiFactorSession;
}

export type PhoneInfoOptions =
  | string
  | PhoneSingleFactorInfoOptions
  | PhoneMultiFactorEnrollInfoOptions
  | PhoneMultiFactorSignInInfoOptions;

export interface PhoneAuthSnapshot {
  readonly state: "sent" | "timeout" | "verified" | "error";
  readonly verificationId: string;
  readonly code: string | null;
  readonly error: FirebaseError | null;
}

interface SentCode {
  verificationId: string;
  retrieves: boolean;
}

const resendTokens = new WeakMap<Auth, Map<string, string>>();

function skipsVerification(auth: Auth): boolean {
  return auth.emulatorConfig !== null || auth.settings.appVerificationDisabledForTesting;
}

async function proofFrom(auth: Auth, verifier: ApplicationVerifier | undefined): Promise<Reply> {
  if (verifier) return { recaptchaToken: await verifier.verify() };
  if (skipsVerification(auth)) return {};
  throw authError("missingAppCredential", "a second factor by SMS needs an ApplicationVerifier");
}

function sessionInfoOf(reply: Reply, holder?: string): string {
  const held = holder === undefined ? reply : reply[holder];
  const sessionInfo = typeof held === "object" && held !== null ? textOf(held as Reply, "sessionInfo") : null;
  if (sessionInfo === null) throw authError("invalidResponse", "the reply has no usable sessionInfo");
  return sessionInfo;
}

async function sendCode(
  auth: Auth,
  phoneNumber: string,
  verifier: ApplicationVerifier | undefined,
  forceResend: boolean,
  timeoutMs?: number,
): Promise<SentCode> {
  if (phoneNumber.trim() === "") throw authError("missingPhoneNumber", "the phone number is empty");
  if (verifier || skipsVerification(auth)) {
    const proof = await proofFrom(auth, verifier);
    const reply = await auth.post("accounts:sendVerificationCode", { phoneNumber, ...proof });
    return { verificationId: sessionInfoOf(reply), retrieves: false };
  }
  const tokens = resendTokens.get(auth) ?? new Map<string, string>();
  resendTokens.set(auth, tokens);
  const { verificationId, resendToken } = await verifyPhone({
    app: auth.app.name,
    phoneNumber,
    timeoutMs,
    resendToken: forceResend ? tokens.get(phoneNumber) : undefined,
    forceRecaptcha: auth.settings.forceRecaptchaFlowForTesting || undefined,
    testSmsCode: auth.settings.autoRetrievedSmsCode(phoneNumber),
  });
  if (resendToken) tokens.set(phoneNumber, resendToken);
  return { verificationId, retrieves: platform.os === "android" };
}

export async function sendConfirmation(
  auth: Auth,
  phoneNumber: string,
  verifier: ApplicationVerifier | undefined,
  forceResend: boolean,
  finish: (credential: PhoneAuthCredential) => Promise<UserCredential>,
): Promise<ConfirmationResult> {
  const { verificationId } = await sendCode(auth, phoneNumber, verifier, forceResend);
  return {
    verificationId,
    confirm: async (code) => finish(new PhoneAuthCredential(verificationId, code)),
  };
}

export async function verifyPhoneNumberForMultiFactor(
  auth: Auth,
  { phoneNumber, session }: PhoneMultiFactorEnrollInfoOptions,
  verifier?: ApplicationVerifier,
): Promise<string> {
  const user = session.enrolling();
  const phoneEnrollmentInfo = { phoneNumber, ...(await proofFrom(auth, verifier)) };
  const reply = await auth.userPost(user, "accounts/mfaEnrollment:start", { phoneEnrollmentInfo }, "v2");
  return sessionInfoOf(reply, "phoneSessionInfo");
}

export async function verifyPhoneNumberWithMultiFactorInfo(
  auth: Auth,
  factor: MultiFactorInfo | string,
  session: MultiFactorSession,
  verifier?: ApplicationVerifier,
): Promise<string> {
  const reply = await auth.post(
    "accounts/mfaSignIn:start",
    {
      mfaPendingCredential: session.signingIn(),
      mfaEnrollmentId: typeof factor === "string" ? factor : factor.uid,
      phoneSignInInfo: await proofFrom(auth, verifier),
    },
    "v2",
  );
  return sessionInfoOf(reply, "phoneResponseInfo");
}

export class PhoneAuthProvider {
  static readonly PROVIDER_ID = "phone";
  static readonly PHONE_SIGN_IN_METHOD = "phone";
  readonly providerId = "phone";

  constructor(private readonly auth: Auth) {}

  static credential(verificationId: string, verificationCode: string): PhoneAuthCredential {
    return new PhoneAuthCredential(verificationId, verificationCode);
  }

  static credentialFromResult(result: UserCredential): PhoneAuthCredential | null {
    return result.credential instanceof PhoneAuthCredential ? result.credential : null;
  }

  static credentialFromError(error: unknown): PhoneAuthCredential | null {
    const credential = credentialOf(error);
    return credential instanceof PhoneAuthCredential ? credential : null;
  }

  async verifyPhoneNumber(info: PhoneInfoOptions, verifier?: ApplicationVerifier): Promise<string> {
    const { auth } = this;
    if (typeof info === "string") return (await sendCode(auth, info, verifier, false)).verificationId;
    if (!("session" in info)) return (await sendCode(auth, info.phoneNumber, verifier, false)).verificationId;
    if ("phoneNumber" in info) return verifyPhoneNumberForMultiFactor(auth, info, verifier);
    const factor = info.multiFactorHint ?? info.multiFactorUid;
    if (factor === undefined) throw authError("missingMultiFactorInfo", "the request names no second factor");
    return verifyPhoneNumberWithMultiFactorInfo(auth, factor, info.session, verifier);
  }
}

type SnapshotListener = (snapshot: PhoneAuthSnapshot) => void;

export class PhoneAuthListener {
  private readonly observers = new Set<SnapshotListener>();
  private readonly finished: Promise<PhoneAuthSnapshot>;
  private last: PhoneAuthSnapshot | null = null;

  constructor(run: (show: SnapshotListener) => Promise<PhoneAuthSnapshot>) {
    this.finished = run((snapshot) => this.show(snapshot)).catch((thrown) => {
      const error = toFirebaseError(thrown);
      const verificationId = this.last?.verificationId ?? "";
      this.show({ state: PhoneAuthState.ERROR, verificationId, code: null, error });
      throw error;
    });
    this.finished.catch(() => {});
  }

  on(
    event: string,
    observer: SnapshotListener,
    errorCb?: (error: FirebaseError) => void,
    successCb?: SnapshotListener,
  ): this {
    if (event !== "state_changed") throw authError("invalidArgument", "the only event is state_changed");
    this.observers.add(observer);
    if (this.last !== null) observer(this.last);
    this.finished.then((snapshot) => successCb?.(snapshot), (error) => errorCb?.(error));
    return this;
  }

  then<A = PhoneAuthSnapshot, B = never>(
    onFulfilled?: ((snapshot: PhoneAuthSnapshot) => A | PromiseLike<A>) | null,
    onRejected?: ((error: FirebaseError) => B | PromiseLike<B>) | null,
  ): Promise<A | B> {
    return this.finished.then(onFulfilled, onRejected);
  }

  catch<B = never>(onRejected?: ((error: FirebaseError) => B | PromiseLike<B>) | null): Promise<PhoneAuthSnapshot | B> {
    return this.finished.catch(onRejected);
  }

  private show(snapshot: PhoneAuthSnapshot): void {
    this.last = snapshot;
    for (const observer of [...this.observers]) observer(snapshot);
  }
}

function snapshotOf(state: PhoneAuthSnapshot["state"], verificationId: string, code: string | null = null) {
  return { state, verificationId, code, error: null };
}

async function retrievedCode(
  verificationId: string,
  early: PhoneAuthSnapshot | null,
  watch: (listener: SnapshotListener) => void,
  timeoutMs: number,
): Promise<PhoneAuthSnapshot> {
  if (early?.verificationId === verificationId) return early;
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(snapshotOf("timeout", verificationId)), timeoutMs);
    watch((snapshot) => {
      if (snapshot.verificationId !== verificationId) return;
      clearTimeout(timer);
      resolve(snapshot);
    });
  });
}

export function verifyPhoneNumber(
  auth: Auth,
  phoneNumber: string,
  timeoutSecondsOrForceResend?: number | boolean,
  forceResend?: boolean,
  verifier?: ApplicationVerifier,
): PhoneAuthListener {
  const seconds = typeof timeoutSecondsOrForceResend === "number" ? timeoutSecondsOrForceResend : undefined;
  const resend = forceResend ?? timeoutSecondsOrForceResend === true;
  const timeoutMs = (seconds ?? AUTO_RETRIEVAL_SECONDS) * 1000;
  return new PhoneAuthListener(async (show) => {
    let early: PhoneAuthSnapshot | null = null;
    let heard: SnapshotListener = (snapshot) => {
      early = snapshot;
    };
    const stops = [
      nativeOn("firebase.auth.codeAutoRetrieved", ({ verificationId, code }) =>
        heard(snapshotOf("verified", verificationId, code)),
      ),
      nativeOn("firebase.auth.codeAutoRetrievalTimeout", ({ verificationId }) =>
        heard(snapshotOf("timeout", verificationId)),
      ),
    ];
    try {
      const sent = await sendCode(auth, phoneNumber, verifier, resend, seconds === undefined ? undefined : timeoutMs);
      const snapshot = snapshotOf("sent", sent.verificationId);
      show(snapshot);
      if (!sent.retrieves) return snapshot;
      const watch = (listener: SnapshotListener) => {
        heard = listener;
      };
      const last = await retrievedCode(sent.verificationId, early, watch, timeoutMs);
      show(last);
      return last;
    } finally {
      for (const stop of stops) stop();
    }
  });
}
