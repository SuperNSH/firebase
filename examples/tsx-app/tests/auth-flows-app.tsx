import { mount, signal, Storage, Text, View } from "nsh";
import {
  AUTH_CODES,
  ActionCodeURL,
  Auth,
  applyActionCode,
  beforeAuthStateChanged,
  type ApplicationVerifier,
  checkActionCode,
  confirmPasswordReset,
  connectAuthEmulator,
  createUserWithEmailAndPassword,
  deleteUser,
  EmailAuthProvider,
  fetchSignInMethodsForEmail,
  getAdditionalUserInfo,
  getAuth,
  getCustomAuthDomain,
  getIdTokenResult,
  getMultiFactorResolver,
  getRedirectResult,
  GithubAuthProvider,
  GoogleAuthProvider,
  initializeAuth,
  initializeRecaptchaConfig,
  inMemoryPersistence,
  isSignInWithEmailLink,
  type KeyValueStore,
  linkWithCredential,
  MemoryStore,
  multiFactor,
  OAuthCredential,
  onAuthStateChanged,
  onIdTokenChanged,
  onUserChanged,
  parseActionCodeURL,
  PhoneAuthProvider,
  PhoneMultiFactorGenerator,
  reauthenticateWithCredential,
  RecaptchaVerifier,
  reload,
  revokeToken,
  sendEmailVerification,
  sendPasswordResetEmail,
  sendSignInLinkToEmail,
  setLanguageCode,
  setPersistence,
  signInAnonymously,
  signInWithCredential,
  signInWithCustomToken,
  signInWithEmailAndPassword,
  signInWithEmailLink,
  signInWithPhoneNumber,
  signInWithPopup,
  signOut,
  storeKey,
  TotpMultiFactorGenerator,
  unlink,
  updateCurrentUser,
  updatePassword,
  updatePhoneNumber,
  updateProfile,
  useUserAccessGroup,
  type User,
  validatePassword,
  verifyBeforeUpdateEmail,
  verifyPasswordResetCode,
  verifyPhoneNumber,
  verifyPhoneNumberForMultiFactor,
  verifyPhoneNumberWithMultiFactorInfo,
} from "nsh-firebase/auth";
import { deleteApp, demoOptions, type FirebaseApp, FirebaseError, initializeApp } from "nsh-firebase/core";

const PASSWORD = "fake-password-1";
const EMULATOR = "http://127.0.0.1:19099/emulator/v1/projects/demo-nsh";
const ENDPOINT = "http://127.0.0.1:19099";
const PRODUCTION = {
  apiKey: "fake-key",
  appId: "1:000000000000:web:demo",
  projectId: "demo-nsh",
  authDomain: "demo-nsh.firebaseapp.com",
};

const line = signal("running");

function freshAuth(store: KeyValueStore = new MemoryStore()): Auth {
  return new Auth(initializeApp(demoOptions()), store);
}

function unemulatedAuth(): Auth {
  return new Auth(initializeApp({ ...PRODUCTION, authURL: ENDPOINT }, "unemulated"), new MemoryStore());
}

const unique = () => `${Date.now()}${Math.floor(Math.random() * 1e6)}`;
const newEmail = () => `flow-${unique()}@demo-nsh.test`;
const newPhone = () => `+1555${unique().slice(-7)}`;

async function codeOf(work: Promise<unknown>): Promise<string> {
  try {
    await work;
    return "resolved";
  } catch (error) {
    return error instanceof FirebaseError ? error.code : String(error);
  }
}

async function lastOob(email: string): Promise<{ oobCode: string; oobLink: string }> {
  const { oobCodes } = await (await fetch(`${EMULATOR}/oobCodes`)).json();
  return oobCodes.filter((entry: { email: string }) => entry.email === email).at(-1);
}

async function lastSms(phoneNumber: string): Promise<string> {
  const { verificationCodes } = await (await fetch(`${EMULATOR}/verificationCodes`)).json();
  return verificationCodes.filter((entry: { phoneNumber: string }) => entry.phoneNumber === phoneNumber).at(-1).code;
}

async function verifiedUser(auth: Auth, email: string): Promise<User> {
  const { user } = await createUserWithEmailAndPassword(auth, email, PASSWORD);
  await sendEmailVerification(user);
  await applyActionCode(auth, (await lastOob(email)).oobCode);
  await reload(user);
  return user;
}

const googleToken = (sub: string, email: string) =>
  JSON.stringify({ sub, email, email_verified: true, name: "Flow User" });

class SlowStore implements KeyValueStore {
  release: () => void = () => {};
  private readonly opened = new Promise<void>((resolve) => {
    this.release = resolve;
  });
  private readonly inner = new MemoryStore();

  seed(entries: Record<string, string>): void {
    this.inner.seed(entries);
  }

  async get(key: string): Promise<string | null> {
    await this.opened;
    return this.inner.get(key);
  }

  set(key: string, value: string): Promise<void> {
    return this.inner.set(key, value);
  }

  remove(key: string): Promise<void> {
    return this.inner.remove(key);
  }
}

class StuckStore extends MemoryStore {
  remove(): Promise<void> {
    return new Promise(() => {});
  }

  setAccessGroup(): Promise<void> {
    return new Promise(() => {});
  }
}

const brokenStore: KeyValueStore = {
  get: () => Promise.reject(new Error("the disk is gone")),
  set: () => Promise.reject(new Error("the disk is gone")),
  remove: () => Promise.reject(new Error("the disk is gone")),
};

const staleRecord = (uid: string) =>
  JSON.stringify({
    v: 1,
    uid,
    email: "old@demo-nsh.test",
    isAnonymous: false,
    idToken: "old-token",
    refreshToken: "old-refresh",
    expiresAtMs: 1_999_999_999_999,
    nextRefreshAtMs: 1_999_999_699_999,
  });

const scenarios: Record<string, () => Promise<unknown>> = {
  async profile() {
    const auth = freshAuth();
    const email = newEmail();
    const created = await createUserWithEmailAndPassword(auth, email, PASSWORD);
    const { user } = created;
    const before = { displayName: user.displayName, emailVerified: user.emailVerified };
    await updateProfile(user, { displayName: "Ada", photoURL: "https://demo-nsh.test/a.png" });
    const named = [user.displayName, user.photoURL, auth.currentUser()?.displayName];
    await updateProfile(user, { displayName: null });
    const result = await getIdTokenResult(user);
    return {
      isNewUser: getAdditionalUserInfo(created)?.isNewUser,
      operationType: created.operationType,
      before,
      named,
      cleared: user.displayName,
      providers: user.providerData.map((info) => info.providerId),
      created: typeof user.metadata.creationTime,
      provider: result.signInProvider,
      sub: result.claims.sub === user.uid,
      methods: await fetchSignInMethodsForEmail(auth, email),
      token: typeof (await user.getIdToken(true)),
    };
  },

  async emailActions() {
    const auth = freshAuth();
    const email = newEmail();
    const { user } = await createUserWithEmailAndPassword(auth, email, PASSWORD);
    await sendEmailVerification(user);
    const verify = await lastOob(email);
    const info = await checkActionCode(auth, verify.oobCode);
    await applyActionCode(auth, verify.oobCode);
    await reload(user);
    const reused = await codeOf(applyActionCode(auth, verify.oobCode));
    await sendPasswordResetEmail(auth, email);
    const reset = await lastOob(email);
    const resetEmail = await verifyPasswordResetCode(auth, reset.oobCode);
    await confirmPasswordReset(auth, reset.oobCode, "fake-password-2");
    const old = await codeOf(signInWithEmailAndPassword(auth, email, PASSWORD));
    const { user: again } = await signInWithEmailAndPassword(auth, email, "fake-password-2");
    const moved = newEmail();
    await verifyBeforeUpdateEmail(again, moved);
    const change = await lastOob(email);
    const changeInfo = await checkActionCode(auth, change.oobCode);
    await applyActionCode(auth, change.oobCode);
    const { user: final } = await signInWithEmailAndPassword(auth, moved, "fake-password-2");
    return {
      operation: info.operation,
      sameEmail: info.data.email === email,
      emailVerified: user.emailVerified,
      reused,
      resetEmail: resetEmail === email,
      old,
      change: [changeInfo.operation, changeInfo.data.email === moved, changeInfo.data.previousEmail === email],
      moved: final.uid === user.uid && final.email === moved,
    };
  },

  async emailLink() {
    const auth = freshAuth();
    const email = newEmail();
    await sendSignInLinkToEmail(auth, email, { url: "http://localhost/finish", handleCodeInApp: true });
    const { oobLink } = await lastOob(email);
    const isLink = isSignInWithEmailLink(auth, oobLink);
    const result = await signInWithEmailLink(auth, email, oobLink);
    return {
      isLink,
      isNewUser: result.additionalUserInfo.isNewUser,
      email: result.user.email === email,
      emailVerified: result.user.emailVerified,
      notALink: isSignInWithEmailLink(auth, "https://demo-nsh.test/?mode=resetPassword&oobCode=c&apiKey=k"),
    };
  },

  async federated() {
    const auth = freshAuth();
    const email = newEmail();
    const sub = unique();
    const credential = GoogleAuthProvider.credential(googleToken(sub, email));
    const first = await signInWithCredential(auth, credential);
    const again = await signInWithCredential(auth, credential);
    const { user: other } = await signInAnonymously(auth);
    let carried = false;
    const taken = await codeOf(
      linkWithCredential(other, credential).catch((error) => {
        carried = GoogleAuthProvider.credentialFromError(error) instanceof OAuthCredential;
        throw error;
      }),
    );
    return {
      providerId: first.providerId,
      isNewUser: [first.additionalUserInfo.isNewUser, again.additionalUserInfo.isNewUser],
      profileName: first.additionalUserInfo.profile?.name,
      displayName: first.user.displayName,
      sameUser: first.user.uid === again.user.uid,
      fromResult: GoogleAuthProvider.credentialFromResult(first)?.providerId,
      taken,
      carried,
    };
  },

  async linking() {
    const auth = freshAuth();
    const { user } = await signInAnonymously(auth);
    const sameAnonymous = (await signInAnonymously(auth)).user.uid === user.uid;
    const email = newEmail();
    const linked = await linkWithCredential(user, EmailAuthProvider.credential(email, PASSWORD));
    const twice = await codeOf(linkWithCredential(user, EmailAuthProvider.credential(email, PASSWORD)));
    await linkWithCredential(user, GoogleAuthProvider.credential(googleToken(unique(), email)));
    const providers = user.providerData.map((info) => info.providerId).sort();
    await unlink(user, "google.com");
    const absent = await codeOf(unlink(user, GithubAuthProvider.PROVIDER_ID));
    await updatePassword(user, "fake-password-2");
    await reauthenticateWithCredential(user, EmailAuthProvider.credential(email, "fake-password-2"));
    const strangerEmail = newEmail();
    const stranger = new Auth(auth.app, new MemoryStore());
    await createUserWithEmailAndPassword(stranger, strangerEmail, PASSWORD);
    const mismatch = await codeOf(
      reauthenticateWithCredential(user, EmailAuthProvider.credential(strangerEmail, PASSWORD)),
    );
    await deleteUser(user);
    return {
      sameAnonymous,
      operationType: linked.operationType,
      sameUser: linked.user.uid === user.uid,
      isAnonymous: linked.user.isAnonymous,
      twice,
      providers,
      left: user.providerData.map((info) => info.providerId),
      absent,
      mismatch,
      afterDelete: auth.currentUser(),
      gone: await codeOf(signInWithEmailAndPassword(auth, email, "fake-password-2")),
    };
  },

  async phone() {
    const auth = freshAuth();
    const phone = newPhone();
    const confirmation = await signInWithPhoneNumber(auth, phone);
    const wrong = await codeOf(confirmation.confirm("000000"));
    const result = await confirmation.confirm(await lastSms(phone));
    const { user } = result;
    const moved = newPhone();
    const id = await new PhoneAuthProvider(auth).verifyPhoneNumber(moved);
    await updatePhoneNumber(user, PhoneAuthProvider.credential(id, await lastSms(moved)));
    const snapshot = await verifyPhoneNumber(auth, newPhone());
    const { user: other } = await signInAnonymously(new Auth(auth.app, new MemoryStore()));
    const takenId = await new PhoneAuthProvider(auth).verifyPhoneNumber(moved);
    const taken = await codeOf(
      linkWithCredential(other, PhoneAuthProvider.credential(takenId, await lastSms(moved))),
    );
    return {
      wrong,
      providerId: result.providerId,
      phone: result.additionalUserInfo.isNewUser,
      moved: user.phoneNumber === moved,
      state: snapshot.state,
      taken,
      invalid: await codeOf(signInWithPhoneNumber(auth, "nonsense")),
      empty: await codeOf(signInWithPhoneNumber(auth, " ")),
    };
  },

  async multiFactor() {
    const auth = freshAuth();
    const email = newEmail();
    const user = await verifiedUser(auth, email);
    const phone = newPhone();
    const session = await multiFactor(user).getSession();
    const id = await verifyPhoneNumberForMultiFactor(auth, { phoneNumber: phone, session });
    const assertion = PhoneMultiFactorGenerator.assertion(PhoneAuthProvider.credential(id, await lastSms(phone)));
    await multiFactor(user).enroll(assertion, "work phone");
    const enrolled = multiFactor(user).enrolledFactors.map((factor) => [factor.factorId, factor.displayName]);
    await signOut(auth);
    let caught: unknown;
    const needed = await codeOf(
      signInWithEmailAndPassword(auth, email, PASSWORD).catch((error) => {
        caught = error;
        throw error;
      }),
    );
    const resolver = getMultiFactorResolver(auth, caught);
    const signInId = await verifyPhoneNumberWithMultiFactorInfo(auth, resolver.hints[0], resolver.session);
    const wrong = await codeOf(
      resolver.resolveSignIn(PhoneMultiFactorGenerator.assertion(PhoneAuthProvider.credential(signInId, "000000"))),
    );
    const resolved = await resolver.resolveSignIn(
      PhoneMultiFactorGenerator.assertion(PhoneAuthProvider.credential(signInId, await lastSms(phone))),
    );
    const second = (await getIdTokenResult(resolved.user)).signInSecondFactor;
    await multiFactor(resolved.user).unenroll(multiFactor(resolved.user).enrolledFactors[0]);
    const left = multiFactor(resolved.user).enrolledFactors.length;
    const { user: plain } = await signInWithEmailAndPassword(auth, email, PASSWORD);
    return { enrolled, needed, hint: resolver.hints[0].displayName, wrong, second, left, plain: plain.uid === user.uid };
  },

  async tenants() {
    const auth = freshAuth();
    auth.tenantId = "tenant-a";
    const { user } = await createUserWithEmailAndPassword(auth, newEmail(), PASSWORD);
    await user.getIdToken(true);
    await updateProfile(user, { displayName: "Tenant" });
    auth.tenantId = "tenant-b";
    const mismatch = await codeOf(updateCurrentUser(auth, user));
    return { tenantId: user.tenantId, displayName: user.displayName, mismatch };
  },

  async customToken() {
    const auth = freshAuth();
    const uid = `custom-${unique()}`;
    const { user, additionalUserInfo } = await signInWithCustomToken(auth, JSON.stringify({ uid, claims: { role: "x" } }));
    const { claims } = await getIdTokenResult(user);
    return { uid: user.uid === uid, anonymous: user.isAnonymous, provider: additionalUserInfo.providerId, role: claims.role };
  },

  async observers() {
    const auth = freshAuth();
    const heard: string[] = [];
    onAuthStateChanged(auth, (user) => heard.push(user ? "state:in" : "state:out"));
    onIdTokenChanged(auth, { next: (user) => heard.push(user ? "token:in" : "token:out") });
    onUserChanged(auth, (user) => heard.push(user ? `user:${user.displayName}` : "user:out"));
    await auth.authStateReady();
    const { user } = await signInAnonymously(auth);
    await updateProfile(user, { displayName: "Ada" });
    await signOut(auth);
    return heard;
  },

  async production() {
    const store = new MemoryStore();
    store.seed({ [storeKey("production")]: staleRecord("uid-1") });
    const auth = new Auth(initializeApp(PRODUCTION, "production"), store);
    await auth.authStateReady();
    const refusal = async (work: Promise<unknown>) => {
      const { message } = await work.then(
        () => new Error("resolved"),
        (error: Error) => error,
      );
      return { url: /https:[^ ?]+/.exec(message)?.[0], leaks: message.includes(PRODUCTION.apiKey) };
    };
    return [
      await refusal(createUserWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD)),
      await refusal(auth.refreshNow()),
    ];
  },

  async unemulated() {
    const auth = unemulatedAuth();
    const { user } = await createUserWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    return { uid: user.uid, refreshed: await user.getIdToken(true), hub: await auth.app.authToken() };
  },

  async stuckStore() {
    const auth = freshAuth(new StuckStore());
    await setPersistence(auth, new MemoryStore());
    await setPersistence(auth, new StuckStore());
    return codeOf(useUserAccessGroup(auth, "group"));
  },

  async signOutDuringRefresh() {
    const store = new MemoryStore();
    const auth = freshAuth(store);
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    const refresh = auth.refreshNow();
    await signOut(auth);
    await refresh.catch(() => {});
    return { user: auth.currentUser()?.uid ?? null, stored: await store.get(storeKey(auth.app.name)) };
  },

  async signInDuringRestore() {
    const store = new SlowStore();
    store.seed({ [storeKey("[DEFAULT]")]: staleRecord("stale") });
    const auth = freshAuth(store);
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    store.release();
    await auth.authStateReady();
    return auth.currentUser()?.uid;
  },

  async brokenStore() {
    const auth = freshAuth(brokenStore);
    await auth.authStateReady();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    const uid = auth.currentUser()?.uid;
    await signOut(auth);
    return { uid, after: auth.currentUser() };
  },

  async sharedRefresh() {
    const auth = freshAuth();
    const user = await auth.signInWithEmailAndPassword("demo@demo-nsh.test", PASSWORD);
    return Promise.all([user.getIdToken(true), user.getIdToken(true), auth.refreshNow().then((next) => next.idToken)]);
  },

  async disabledOnRefresh() {
    const auth = freshAuth();
    const { user } = await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    return { code: await codeOf(user.getIdToken(true)), user: auth.currentUser() };
  },

  async blocked() {
    const auth = freshAuth();
    const heard: string[] = [];
    beforeAuthStateChanged(auth, (user) => void heard.push(`first:${user?.uid}`), () => heard.push("undone"));
    const stop = beforeAuthStateChanged(auth, () => {
      throw new Error("not today");
    });
    const code = await codeOf(signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD));
    const refused = auth.currentUser();
    stop();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    return { code, refused, heard, uid: auth.currentUser()?.uid };
  },

  async confirmationNeeded() {
    const auth = freshAuth();
    let credential: OAuthCredential | null = null;
    let email: unknown;
    const code = await codeOf(
      signInWithCredential(auth, GoogleAuthProvider.credential("google-token")).catch((error) => {
        credential = GoogleAuthProvider.credentialFromError(error);
        email = error.customData.email;
        throw error;
      }),
    );
    return { code, email, token: (credential as OAuthCredential | null)?.idToken };
  },

  async totp() {
    const auth = freshAuth();
    const { user } = await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    const secret = await TotpMultiFactorGenerator.generateSecret(await multiFactor(user).getSession());
    await multiFactor(user).enroll(TotpMultiFactorGenerator.assertionForEnrollment(secret, "123456"), "app");
    return {
      secretKey: secret.secretKey,
      codeLength: secret.codeLength,
      deadline: secret.enrollmentCompletionDeadline,
      url: secret.generateQrCodeUrl("a b@x.test", "My App"),
      token: user.idToken,
    };
  },

  async totpSignIn() {
    const auth = freshAuth();
    let caught: unknown;
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD).catch((error) => {
      caught = error;
    });
    const resolver = getMultiFactorResolver(auth, caught);
    const { user } = await resolver.resolveSignIn(
      TotpMultiFactorGenerator.assertionForSignIn(resolver.hints[0].uid, "123456"),
    );
    const leaked = JSON.stringify([String(caught), caught]).includes("pending-secret");
    return { code: (caught as FirebaseError).code, hint: resolver.hints[0].factorId, uid: user.uid, leaked };
  },

  async passwordPolicy() {
    const auth = freshAuth();
    const weak = await validatePassword(auth, "abc");
    const strong = await validatePassword(auth, "Abcdefg1!");
    const { passwordPolicy: _, ...checks } = weak;
    return { checks, strong: strong.isValid, policy: strong.passwordPolicy };
  },

  async revoke() {
    const auth = freshAuth();
    const signedOut = await codeOf(revokeToken(auth, "code"));
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    await revokeToken(auth, "apple-code");
    return signedOut;
  },

  async enterprise() {
    const auth = freshAuth();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    return "signed in";
  },

  async recaptchaConfig() {
    return codeOf(initializeRecaptchaConfig(freshAuth()));
  },

  async phoneProof() {
    const auth = unemulatedAuth();
    const appVerifier: ApplicationVerifier = { type: "recaptcha", verify: async () => "proof" };
    const { verificationId } = await signInWithPhoneNumber(auth, "+15555550100", appVerifier);
    const unproven = await codeOf(signInWithPhoneNumber(auth, "+15555550100"));
    auth.settings.appVerificationDisabledForTesting = true;
    const testing = await codeOf(signInWithPhoneNumber(auth, "+15555550100"));
    return { verificationId, unproven, testing };
  },

  async unavailable() {
    const auth = freshAuth();
    const { user } = await signInAnonymously(auth);
    return {
      popup: await codeOf(signInWithPopup(auth, new GoogleAuthProvider())),
      group: await codeOf(useUserAccessGroup(auth, "group")),
      redirect: await getRedirectResult(auth),
      anonymous: user.isAnonymous,
    };
  },

  async language() {
    const auth = freshAuth();
    await setLanguageCode(auth, "fr");
    await sendPasswordResetEmail(auth, "demo@demo-nsh.test", {
      url: "https://demo-nsh.test/done",
      handleCodeInApp: true,
      iOS: { bundleId: "dev.nsh" },
      android: { packageName: "dev.nsh", installApp: true, minimumVersion: "12" },
      linkDomain: "demo-nsh.test",
    });
    return {
      domain: await getCustomAuthDomain(auth),
      bare: await codeOf(sendSignInLinkToEmail(auth, "a@b.test", { url: "https://demo-nsh.test" })),
      noUrl: await codeOf(sendPasswordResetEmail(auth, "a@b.test", { url: "" })),
    };
  },

  async instances() {
    const app = initializeApp(demoOptions(), "instances");
    const auth = initializeAuth(app, { persistence: inMemoryPersistence });
    connectAuthEmulator(auth, "http://127.0.0.1:19099", { disableWarnings: true });
    let badUrl = "";
    try {
      connectAuthEmulator(auth, "ftp://nowhere");
    } catch (error) {
      badUrl = (error as FirebaseError).code;
    }
    const store = new MemoryStore();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    await setPersistence(auth, store);
    const stored = (await store.get(storeKey("instances")))?.includes("uid-1");
    return { same: getAuth(app) === auth, config: auth.emulatorConfig, badUrl, stored };
  },

  async tokenHub() {
    const auth = freshAuth();
    const { app } = auth;
    const heard: (string | null)[] = [];
    app.onAuthTokenChanged((token) => heard.push(token));
    const before = await app.authToken();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    const during = await app.authToken();
    await signOut(auth);
    return { before, during, after: await app.authToken(), heard };
  },

  async staleToken() {
    const auth = freshAuth();
    const { user } = await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    line.set("signed in");
    await new Promise<void>((resolve) => {
      const stop = onIdTokenChanged(auth, (next) => {
        if (next && next.idToken !== "id-token-1") {
          stop();
          resolve();
        }
      });
    });
    return user.idToken;
  },

  async deletedApp() {
    const auth = freshAuth();
    await signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD);
    const app: FirebaseApp = auth.app;
    await deleteApp(app);
    line.set("deleted");
    await new Promise((resolve) => setTimeout(resolve, 7_200_000));
    return codeOf(signInWithEmailAndPassword(auth, "demo@demo-nsh.test", PASSWORD));
  },

  async recaptcha() {
    const auth = unemulatedAuth();
    const hidden = await codeOf(new RecaptchaVerifier(auth).verify());
    const shown = new RecaptchaVerifier(auth, { timeoutMs: 5_000 });
    shown.shown();
    const page = async () => {
      while (shown.challenge() === null) await new Promise((resolve) => setTimeout(resolve, 10));
      return shown.challenge();
    };
    const solved = shown.verify();
    const challenge = await page();
    shown.receive("nonsense");
    shown.receive(JSON.stringify({ type: "token", token: "proof" }));
    const token = await solved;
    const closed = shown.challenge();
    const expired = codeOf(shown.verify());
    await page();
    shown.receive(JSON.stringify({ type: "expired" }));
    const expiredCode = await expired;
    const cancelled = codeOf(shown.verify());
    await page();
    shown.cancel();
    const cancelledCode = await cancelled;
    const noPage = codeOf(shown.verify());
    await page();
    shown.pageFailed("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM");
    const noPageCode = await noPage;
    const timedOut = await codeOf(shown.verify());
    return {
      hidden,
      baseUrl: challenge?.baseUrl,
      siteKey: challenge?.html?.includes('"site-key"'),
      token,
      closed,
      expired: expiredCode,
      cancelled: cancelledCode,
      noPage: noPageCode,
      timedOut,
    };
  },

  async links() {
    const link = "https://demo-nsh.test/__/auth/action?mode=signIn&oobCode=code&apiKey=key&lang=fr&tenantId=t";
    const wrapped = `https://demo.page.link/?link=${encodeURIComponent(link)}`;
    const parsed = parseActionCodeURL(wrapped);
    return [parsed?.operation, parsed?.code, parsed?.languageCode, parsed?.tenantId, ActionCodeURL.parseLink("nope")];
  },

  async tokens() {
    const auth = freshAuth();
    const { user } = await signInWithCustomToken(auth, "custom");
    const result = await getIdTokenResult(user);
    return {
      times: [result.authTime, result.issuedAtTime, result.expirationTime],
      provider: result.signInProvider,
      expiresAtMs: user.expiresAtMs,
      json: JSON.stringify(user.toJSON()).includes(user.idToken),
      codes: AUTH_CODES.multiFactorAuthRequired,
    };
  },

};

mount(() => (
  <View class="flex-1">
    <Text testID="line">{line()}</Text>
  </View>
));

void (async () => {
  const name = (await Storage.getItem("scenario")) ?? "";
  try {
    line.set(`done ${JSON.stringify((await scenarios[name]()) ?? null)}`);
  } catch (error) {
    line.set(`failed ${error instanceof Error ? error.message : String(error)}`);
  }
})();
