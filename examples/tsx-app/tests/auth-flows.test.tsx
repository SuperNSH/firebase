import { describe, expect, open, test } from "nsh/test";
import type { App, StubRequest } from "nsh/test";

import errors from "../../../contract/engine-vectors/auth/errors.json";

const T0 = 1_767_258_000_000;
const ENTRY = "./auth-flows-app.tsx";
const V1 = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const V2 = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v2";
const KEY = "?key=demo-nsh-fake-api-key";
const SIGN_IN = `POST ${V1}/accounts:signInWithPassword${KEY}`;
const LOOKUP = `POST ${V1}/accounts:lookup${KEY}`;
const REFRESH = `POST http://127.0.0.1:19099/securetoken.googleapis.com/v1/token${KEY}`;

type Route = { status?: number; body?: unknown; delay?: number; error?: string };
type Routes = Record<string, Route | ((request: StubRequest) => Route)>;

const session = (idToken: string, uid: string) => ({ idToken, refreshToken: "refresh-1", expiresIn: "3600", localId: uid });
const signedIn: Routes = {
  [SIGN_IN]: { body: session("id-token-1", "uid-1") },
  [LOOKUP]: { body: { users: [{ localId: "uid-1", email: "demo@demo-nsh.test" }] } },
};
const refreshed = { body: { id_token: "id-token-2", refresh_token: "refresh-2", expires_in: "3600" } };
const refusal = (message: string) => ({ status: 400, body: { error: { code: 400, message } } });

function start(scenario: string, network: Routes, options: { clock?: object } = { clock: { time: T0 } }): Promise<App> {
  return open(ENTRY, { network, storage: { scenario }, ...options });
}

async function outcome(app: App): Promise<unknown> {
  await app.waitUntil(() => app.texts().some((text) => /^(done|failed) /.test(text)));
  const text = app.texts().find((shown) => /^(done|failed) /.test(shown)) as string;
  if (text.startsWith("failed ")) throw new Error(text);
  return JSON.parse(text.slice("done ".length));
}

async function run(scenario: string, network: Routes): Promise<unknown> {
  return outcome(await start(scenario, network));
}

const bodies = (app: App, part: string) =>
  app.requests().flatMap((request) => (request.url.includes(part) ? [JSON.parse(request.body ?? "null")] : []));

function jwt(claims: Record<string, unknown>): string {
  const body = btoa(JSON.stringify(claims)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return `header.${body}.signature`;
}

describe("auth flows", () => {
  test("every server refusal has the code and text of the shared vectors", async () => {
    for (const vector of errors) {
      const app = await start("sharedRefresh", {
        [SIGN_IN]: { status: vector.status, body: { error: { code: vector.status, message: vector.message } } },
      });
      await app.waitFor(`text:failed ${vector.code}: ${vector.text}`);
    }
  }, 90_000);

  test("production options call Google's two hosts, and a refusal there hides the key", async () => {
    expect(await run("production", {})).toEqual([
      { url: "https://identitytoolkit.googleapis.com/v1/accounts:signUp", leaks: false },
      { url: "https://securetoken.googleapis.com/v1/token", leaks: false },
    ]);
  });

  test("a sign-up away from the emulator signs in and refreshes", async () => {
    const result = await run("unemulated", {
      [`POST ${V1}/accounts:signUp?key=fake-key`]: { body: session("id-token-1", "uid-1") },
      [`POST ${V1}/accounts:lookup?key=fake-key`]: { body: { users: [{ localId: "uid-1" }] } },
      "POST http://127.0.0.1:19099/securetoken.googleapis.com/v1/token?key=fake-key": refreshed,
    });
    expect(result).toEqual({ uid: "uid-1", refreshed: "id-token-2", hub: "id-token-2" });
  });

  test("a store that never answers holds nothing up past ten seconds", async () => {
    const app = await start("stuckStore", {});
    for (let step = 0; step < 4; step += 1) await app.clock!.runFor(10_500);
    expect(await outcome(app)).toBe("core/timeout");
  });

  test("a sign-out during a refresh stays signed out", async () => {
    const result = await run("signOutDuringRefresh", { ...signedIn, [REFRESH]: refreshed });
    expect(result).toEqual({ user: null, stored: null });
  });

  test("a sign-in during the restore keeps the new user", async () => {
    expect(await run("signInDuringRestore", signedIn)).toBe("uid-1");
  });

  test("a store that rejects never stops a sign-in or a sign-out", async () => {
    expect(await run("brokenStore", signedIn)).toEqual({ uid: "uid-1", after: null });
  });

  test("concurrent refreshes share one request", async () => {
    const app = await start("sharedRefresh", { ...signedIn, [REFRESH]: refreshed });
    expect(await outcome(app)).toEqual(["id-token-2", "id-token-2", "id-token-2"]);
    expect(app.requests().filter((request) => request.url.includes("securetoken")).length).toBe(1);
  });

  test("the token refreshes by itself before it expires", async () => {
    const app = await start("staleToken", { ...signedIn, [REFRESH]: refreshed });
    await app.waitFor("text:signed in");
    await app.clock!.runFor(3_299_000);
    await app.waitFor("text:signed in");
    await app.clock!.runFor(2_000);
    expect(await outcome(app)).toBe("id-token-2");
  });

  test("a failed refresh is tried again", async () => {
    let tries = 0;
    const app = await start("staleToken", {
      ...signedIn,
      [REFRESH]: () => {
        tries += 1;
        return tries < 3 ? { error: "offline" } : refreshed;
      },
    });
    await app.waitFor("text:signed in");
    await app.clock!.runFor(3_301_000);
    await app.clock!.runFor(31_000);
    await app.clock!.runFor(61_000);
    expect(await outcome(app)).toBe("id-token-2");
    expect(tries).toBe(3);
  });

  test("a deleted app refreshes no more and refuses calls", async () => {
    const app = await start("deletedApp", { ...signedIn, [REFRESH]: refreshed });
    await app.waitFor("text:deleted");
    await app.clock!.fastForward(7_200_000);
    expect(await outcome(app)).toBe("core/app-deleted");
    expect(app.requests().some((request) => request.url.includes("securetoken"))).toBe(false);
  });

  test("an account disabled on the server signs out on refresh", async () => {
    const result = await run("disabledOnRefresh", { ...signedIn, [REFRESH]: refusal("USER_DISABLED") });
    expect(result).toEqual({ code: "auth/user-disabled", user: null });
  });

  test("a callback before the state change can refuse it", async () => {
    expect(await run("blocked", signedIn)).toEqual({
      code: "auth/login-blocked",
      refused: null,
      heard: ["first:uid-1", "undone", "first:uid-1"],
      uid: "uid-1",
    });
  });

  test("an account with another sign-in method hands back the credential", async () => {
    const result = await run("confirmationNeeded", {
      [`POST ${V1}/accounts:signInWithIdp${KEY}`]: {
        body: {
          needConfirmation: true,
          email: "demo@demo-nsh.test",
          providerId: "google.com",
          oauthIdToken: "google-token",
        },
      },
    });
    expect(result).toEqual({
      code: "auth/account-exists-with-different-credential",
      email: "demo@demo-nsh.test",
      token: "google-token",
    });
  });

  test("a TOTP factor enrolls with its secret", async () => {
    const enrolled = jwt({ sub: "uid-1", exp: 7_200, iat: 3_600 });
    const app = await start("totp", {
      ...signedIn,
      [`POST ${V2}/accounts/mfaEnrollment:start${KEY}`]: {
        body: {
          totpSessionInfo: {
            sharedSecretKey: "SECRET",
            verificationCodeLength: 6,
            hashingAlgorithm: "SHA1",
            periodSec: 30,
            sessionInfo: "totp-session",
            finalizeEnrollmentTime: "2026-01-01T10:00:00Z",
          },
        },
      },
      [`POST ${V2}/accounts/mfaEnrollment:finalize${KEY}`]: { body: { idToken: enrolled, refreshToken: "refresh-2" } },
    });
    expect(await outcome(app)).toEqual({
      secretKey: "SECRET",
      codeLength: 6,
      deadline: "2026-01-01T10:00:00Z",
      url: "otpauth://totp/My%20App:a%20b%40x.test?secret=SECRET&issuer=My%20App&algorithm=SHA1&digits=6&period=30",
      token: enrolled,
    });
    expect(bodies(app, "mfaEnrollment:start")).toEqual([{ totpEnrollmentInfo: {}, idToken: "id-token-1" }]);
    expect(bodies(app, "mfaEnrollment:finalize")).toEqual([
      {
        totpVerificationInfo: { sessionInfo: "totp-session", verificationCode: "123456" },
        displayName: "app",
        idToken: "id-token-1",
      },
    ]);
  });

  test("a TOTP factor finishes a sign-in and no error shows the pending credential", async () => {
    const app = await start("totpSignIn", {
      [SIGN_IN]: {
        body: {
          localId: "uid-1",
          email: "demo@demo-nsh.test",
          mfaPendingCredential: "pending-secret",
          mfaInfo: [{ mfaEnrollmentId: "factor-1", enrolledAt: "2026-01-01T10:00:00Z", totpInfo: {} }],
        },
      },
      [LOOKUP]: { body: { users: [{ localId: "uid-1" }] } },
      [`POST ${V2}/accounts/mfaSignIn:finalize${KEY}`]: {
        body: { idToken: jwt({ sub: "uid-1", exp: 7_200, iat: 3_600 }), refreshToken: "refresh-2" },
      },
    });
    expect(await outcome(app)).toEqual({
      code: "auth/multi-factor-auth-required",
      hint: "totp",
      uid: "uid-1",
      leaked: false,
    });
    expect(bodies(app, "mfaSignIn:finalize")).toEqual([
      {
        mfaPendingCredential: "pending-secret",
        mfaEnrollmentId: "factor-1",
        totpVerificationInfo: { verificationCode: "123456" },
      },
    ]);
  });

  test("a password is checked against the project's policy", async () => {
    const result = await run("passwordPolicy", {
      [`GET ${V2}/passwordPolicy${KEY}`]: {
        body: {
          customStrengthOptions: {
            minPasswordLength: 8,
            containsUppercaseCharacter: true,
            containsNumericCharacter: true,
            containsNonAlphanumericCharacter: true,
          },
          allowedNonAlphanumericCharacters: ["!", "?"],
          enforcementState: "ENFORCEMENT_STATE_UNSPECIFIED",
        },
      },
    });
    expect(result).toEqual({
      checks: {
        isValid: false,
        meetsMinPasswordLength: false,
        containsUppercaseLetter: false,
        containsNumericCharacter: false,
        containsNonAlphanumericCharacter: false,
      },
      strong: true,
      policy: {
        customStrengthOptions: {
          minPasswordLength: 8,
          containsUppercaseLetter: true,
          containsNumericCharacter: true,
          containsNonAlphanumericCharacter: true,
        },
        allowedNonAlphanumericCharacters: "!?",
        enforcementState: "OFF",
        forceUpgradeOnSignin: false,
      },
    });
  });

  test("revoking an Apple token names the user", async () => {
    const app = await start("revoke", { ...signedIn, [`POST ${V2}/accounts:revokeToken${KEY}`]: { body: {} } });
    expect(await outcome(app)).toBe("auth/no-current-user");
    expect(bodies(app, "revokeToken")).toEqual([
      { providerId: "apple.com", tokenType: "CODE", token: "apple-code", idToken: "id-token-1" },
    ]);
  });

  test("enforced reCAPTCHA Enterprise is reported, audited is not", async () => {
    const route = `GET ${V2}/recaptchaConfig${KEY}&clientType=CLIENT_TYPE_WEB&version=RECAPTCHA_ENTERPRISE`;
    const state = (enforcementState: string) => ({
      [route]: {
        body: {
          recaptchaKey: "projects/demo-nsh/keys/k",
          recaptchaEnforcementState: [{ provider: "EMAIL_PASSWORD_PROVIDER", enforcementState }],
        },
      },
    });
    expect(await run("recaptchaConfig", state("ENFORCE"))).toBe("auth/missing-recaptcha-token");
    expect(await run("recaptchaConfig", state("AUDIT"))).toBe("resolved");
  });

  test("an enforced password sign-in sends a reCAPTCHA Enterprise token", async () => {
    const config = `GET ${V2}/recaptchaConfig${KEY}&clientType=CLIENT_TYPE_WEB&version=RECAPTCHA_ENTERPRISE`;
    const asked: unknown[] = [];
    const app = await open(ENTRY, {
      clock: { time: T0 },
      storage: { scenario: "enterprise" },
      network: {
        ...signedIn,
        [SIGN_IN]: (request) =>
          request.body?.includes("captchaResponse")
            ? { body: session("id-token-1", "uid-1") }
            : refusal("MISSING_RECAPTCHA_TOKEN"),
        [config]: { body: { recaptchaKey: "projects/1/keys/enterprise-key" } },
      },
      host: {
        handlers: {
          "firebase.core.capabilities": {
            protocol: 2,
            platform: "web",
            sdkVersion: "13.5.0",
            products: [],
            features: ["recaptcha"],
            configured: true,
          },
          "firebase.auth.recaptcha": (args: unknown) => {
            asked.push(args);
            return { token: "proof" };
          },
        },
      },
    });
    expect(await outcome(app)).toBe("signed in");
    expect(bodies(app, "signInWithPassword").map((body) => body.captchaResponse ?? null)).toEqual([
      null,
      "proof",
      "proof",
    ]);
    expect(bodies(app, "signInWithPassword")[1]).toMatchObject({
      clientType: "CLIENT_TYPE_WEB",
      recaptchaVersion: "RECAPTCHA_ENTERPRISE",
    });
    expect(asked[0]).toEqual({ siteKey: "enterprise-key", action: "signInWithPassword", enterprise: true });
  });

  test("a phone sign-in sends the verifier's proof and needs one outside tests", async () => {
    const app = await start("phoneProof", {
      [`POST ${V1}/accounts:sendVerificationCode?key=fake-key`]: { body: { sessionInfo: "sms-session" } },
    });
    expect(await outcome(app)).toEqual({
      verificationId: "sms-session",
      unproven: "core/unavailable",
      testing: "resolved",
    });
    expect(bodies(app, "sendVerificationCode")).toEqual([
      { phoneNumber: "+15555550100", recaptchaToken: "proof" },
      { phoneNumber: "+15555550100" },
    ]);
  });

  test("what this build cannot do rejects as unavailable", async () => {
    const result = await run("unavailable", {
      [`POST ${V1}/accounts:signUp${KEY}`]: { body: session("anon", "uid-1") },
      [LOOKUP]: { body: { users: [{ localId: "uid-1" }] } },
    });
    expect(result).toEqual({
      popup: "core/unavailable",
      group: "core/unavailable",
      redirect: null,
      anonymous: true,
    });
  });

  test("an email action carries its settings and the language", async () => {
    const app = await start("language", { [`POST ${V1}/accounts:sendOobCode${KEY}`]: { body: {} } });
    expect(await outcome(app)).toEqual({
      domain: "demo-nsh.firebaseapp.com",
      bare: "auth/invalid-argument",
      noUrl: "auth/invalid-continue-uri",
    });
    const sent = app.requests().find((request) => request.url.includes("sendOobCode"));
    expect(JSON.parse(sent!.body!)).toEqual({
      requestType: "PASSWORD_RESET",
      email: "demo@demo-nsh.test",
      continueUrl: "https://demo-nsh.test/done",
      canHandleCodeInApp: true,
      linkDomain: "demo-nsh.test",
      iOSBundleId: "dev.nsh",
      androidPackageName: "dev.nsh",
      androidInstallApp: true,
      androidMinimumVersionCode: "12",
    });
    const headers = JSON.stringify(sent!.headers).toLowerCase();
    expect(headers).toMatch("x-firebase-locale");
  });

  test("one app has one auth, whose store can change", async () => {
    expect(await run("instances", signedIn)).toEqual({
      same: true,
      config: { protocol: "http", host: "127.0.0.1", port: 19099, options: { disableWarnings: true } },
      badUrl: "auth/invalid-emulator-scheme",
      stored: true,
    });
  });

  test("the app's token hub follows the session", async () => {
    expect(await run("tokenHub", signedIn)).toEqual({
      before: null,
      during: "id-token-1",
      after: null,
      heard: ["id-token-1", null],
    });
  });

  test("the observers hear what changed and only that", async () => {
    const names = [undefined, "Ada"];
    let seen = 0;
    const result = await run("observers", {
      [`POST ${V1}/accounts:signUp${KEY}`]: { body: session("anon", "uid-1") },
      [`POST ${V1}/accounts:update${KEY}`]: { body: { localId: "uid-1" } },
      [LOOKUP]: () => ({ body: { users: [{ localId: "uid-1", displayName: names[seen++] }] } }),
    });
    expect(result).toEqual([
      "state:out",
      "token:out",
      "user:out",
      "state:in",
      "token:in",
      "user:null",
      "user:Ada",
      "state:out",
      "token:out",
      "user:out",
    ]);
  });

  test("a reCAPTCHA resolves, refuses, cancels and times out", async () => {
    const app = await start(
      "recaptcha",
      { [`GET ${V1}/recaptchaParams?key=fake-key`]: { body: { recaptchaSiteKey: "site-key" } } },
      {},
    );
    await app.waitUntil(() => app.texts().some((text) => /^(done|failed) /.test(text)), { timeout: 20_000 });
    expect(await outcome(app)).toEqual({
      hidden: "auth/invalid-argument",
      baseUrl: "https://demo-nsh.firebaseapp.com/",
      siteKey: true,
      token: "proof",
      closed: null,
      expired: "auth/captcha-check-failed",
      cancelled: "core/cancelled",
      noPage: "core/unavailable",
      timedOut: "core/timeout",
    });
  });

  test("an action link is read through its wrappers", async () => {
    expect(await run("links", {})).toEqual(["EMAIL_SIGNIN", "code", "fr", "t", null]);
  });

  test("a token tells its times and its provider", async () => {
    const idToken = jwt({
      sub: "uid-1",
      auth_time: 1_767_258_000,
      iat: 1_767_258_000,
      exp: 1_767_261_600,
      firebase: { sign_in_provider: "custom" },
    });
    const result = await run("tokens", {
      [`POST ${V1}/accounts:signInWithCustomToken${KEY}`]: { body: { idToken, refreshToken: "refresh-1" } },
    });
    expect(result).toEqual({
      times: ["2026-01-01T09:00:00.000Z", "2026-01-01T09:00:00.000Z", "2026-01-01T10:00:00.000Z"],
      provider: "custom",
      expiresAtMs: T0 + 3_600_000,
      json: false,
      codes: "auth/multi-factor-auth-required",
    });
  });
});
