import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "./web-popup-app.tsx";
const PAGE = "https://app.example.test/start?tab=1";
const CALLBACK = "https://app.example.test/__/nsh-firebase/callback";
const RETURNED = `${CALLBACK}?state=s1&code=c1`;
const AUTH_URI = "https://accounts.google.test/o/oauth2/auth?client_id=fake";
const V1 = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const KEY = "?key=demo-nsh-fake-api-key";
const CREATE = `POST ${V1}/accounts:createAuthUri${KEY}`;
const IDP = `POST ${V1}/accounts:signInWithIdp${KEY}`;
const SIGN_UP = `POST ${V1}/accounts:signUp${KEY}`;
const LOOKUP = `POST ${V1}/accounts:lookup${KEY}`;

const capabilities = {
  protocol: 2,
  platform: "web",
  sdkVersion: "13.5.0",
  products: [],
  features: ["session", "recaptcha"],
  configured: true,
};

const coded = (code: string, message: string) => new Error(`nshfb2:${JSON.stringify({ code, message })}`);

const network = {
  [CREATE]: { body: { authUri: AUTH_URI, sessionId: "session-1", providerId: "google.com" } },
  [IDP]: {
    body: {
      idToken: "id-token-google",
      refreshToken: "refresh-1",
      expiresIn: "3600",
      localId: "uid-google",
      providerId: "google.com",
      oauthIdToken: "google-id-token",
      email: "popup@demo-nsh.test",
    },
  },
  [SIGN_UP]: { body: { idToken: "id-token-anon", refreshToken: "refresh-0", expiresIn: "3600", localId: "uid-google" } },
  [LOOKUP]: { body: { users: [{ localId: "uid-google", email: "popup@demo-nsh.test" }] } },
};

type OpenSession = (args: { url: string; callbackScheme: string }) => unknown;

function start(scenario: string, openSession: OpenSession, routes: Record<string, object> = network): Promise<App> {
  return open(ENTRY, {
    platform: "web",
    modules: { nsh: { "UrlScheme.url": PAGE } },
    network: routes,
    storage: { scenario },
    host: {
      handlers: {
        "firebase.core.capabilities": capabilities,
        "firebase.auth.openSession": openSession,
      },
    },
  });
}

async function outcome(app: App): Promise<unknown> {
  await app.waitUntil(() => app.texts().some((text) => /^(done|failed) /.test(text)));
  const text = app.texts().find((shown) => /^(done|failed) /.test(shown)) as string;
  if (text.startsWith("failed ")) throw new Error(text);
  return JSON.parse(text.slice("done ".length));
}

const bodies = (app: App, part: string) =>
  app.requests().flatMap((request) => (request.url.includes(part) ? [JSON.parse(request.body ?? "null")] : []));

const returns = () => ({ url: RETURNED });

describe("web popup sign-in", () => {
  test("a popup asks for an auth URI on the page origin and signs in with what the window returned", async () => {
    const app = await start("signIn", returns);
    expect(await outcome(app)).toEqual({ uid: "uid-google", operation: "signIn", provider: "google.com" });
    expect(bodies(app, "accounts:createAuthUri")).toEqual([
      {
        providerId: "google.com",
        continueUri: CALLBACK,
        oauthScope: "email",
        customParameter: { prompt: "select_account" },
      },
    ]);
    expect(app.host.calls().filter(({ name }) => name === "firebase.auth.openSession")).toEqual([
      { name: "firebase.auth.openSession", data: { url: AUTH_URI, callbackScheme: CALLBACK } },
    ]);
    expect(bodies(app, "accounts:signInWithIdp")).toEqual([
      { requestUri: RETURNED, sessionId: "session-1", returnIdpCredential: true, returnSecureToken: true },
    ]);
  });

  test("a popup on a second app runs against that app's project", async () => {
    const second = Object.fromEntries(
      Object.entries(network).map(([route, reply]) => [route.replace("demo-nsh-fake-api-key", "demo-nsh-second-api-key"), reply]),
    );
    const app = await start("secondary", returns, second);
    expect(await outcome(app)).toEqual({ uid: "uid-google", operation: "signIn", provider: "google.com" });
    const asked = app.requests().filter((request) => request.url.includes("accounts:createAuthUri"));
    expect(asked.map((request) => request.url.endsWith("?key=demo-nsh-second-api-key"))).toEqual([true]);
  });

  test("the redirect form runs the same popup", async () => {
    const app = await start("redirect", returns);
    expect(await outcome(app)).toEqual({ uid: "uid-google", operation: "signIn", provider: "google.com" });
    expect(bodies(app, "accounts:signInWithIdp")).toHaveLength(1);
  });

  test("a link sends the signed-in user's token with the returned URL", async () => {
    const app = await start("link", returns);
    expect(await outcome(app)).toEqual({ uid: "uid-google", operation: "link", provider: "google.com" });
    expect(bodies(app, "accounts:signInWithIdp")).toEqual([
      {
        requestUri: RETURNED,
        sessionId: "session-1",
        returnIdpCredential: true,
        returnSecureToken: true,
        idToken: "id-token-anon",
      },
    ]);
  });

  test("a reauthentication never creates an account", async () => {
    const app = await start("reauthenticate", returns);
    expect(await outcome(app)).toEqual({ uid: "uid-google", operation: "reauthenticate", provider: "google.com" });
    expect(bodies(app, "accounts:signInWithIdp")[1]).toEqual({
      requestUri: RETURNED,
      sessionId: "session-1",
      returnIdpCredential: true,
      returnSecureToken: true,
      autoCreate: false,
    });
  });

  test("a closed window is core/cancelled and posts nothing to signInWithIdp", async () => {
    const app = await start("refused", () => {
      throw coded("core/cancelled", "the sign-in window was closed");
    });
    expect(await outcome(app)).toBe("core/cancelled");
    expect(bodies(app, "accounts:signInWithIdp")).toEqual([]);
  });

  test("a blocked window is auth/popup-blocked", async () => {
    const app = await start("refused", () => {
      throw coded("auth/popup-blocked", "the browser blocked the sign-in window");
    });
    expect(await outcome(app)).toBe("auth/popup-blocked");
  });

  test("without the page host a popup is core/unavailable", async () => {
    const app = await open(ENTRY, {
      platform: "web",
      modules: { nsh: { "UrlScheme.url": PAGE } },
      network,
      storage: { scenario: "refused" },
    });
    expect(await outcome(app)).toBe("core/unavailable");
    expect(bodies(app, "accounts:signInWithIdp")).toEqual([]);
  });
});
