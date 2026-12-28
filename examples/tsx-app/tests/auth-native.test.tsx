import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "./auth-native-app.tsx";
const V1 = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const KEY = "?key=demo-nsh-fake-api-key";
const IDP = `POST ${V1}/accounts:signInWithIdp${KEY}`;
const LOOKUP = `POST ${V1}/accounts:lookup${KEY}`;

const network = {
  [IDP]: {
    body: { idToken: "id-token-native", refreshToken: "refresh-1", expiresIn: "3600", localId: "uid-native" },
  },
  [LOOKUP]: { body: { users: [{ localId: "uid-native" }] } },
};

async function run(scenario: string, routes = network): Promise<{ app: App; value: unknown }> {
  const app = await open(ENTRY, { platform: "ios", network: routes, storage: { scenario } });
  await app.waitUntil(() => app.texts().some((text) => /^(done|failed) /.test(text)));
  const text = app.texts().find((shown) => /^(done|failed) /.test(shown)) as string;
  if (text.startsWith("failed ")) throw new Error(text);
  return { app, value: JSON.parse(text.slice("done ".length)) };
}

const outcome = async (scenario: string) => (await run(scenario)).value;

const idpBodies = (app: App) =>
  app.requests().flatMap((request) =>
    request.url.includes("accounts:signInWithIdp") ? [JSON.parse(request.body ?? "null")] : [],
  );

describe("native sign-in session", () => {
  test("a session that outlives its deadline is core/timeout", async () => {
    expect(await outcome("deadline")).toBe("core/timeout");
  });

  test("an aborted session is core/cancelled", async () => {
    expect(await outcome("abort")).toBe("core/cancelled");
  });

  test("a session aborted before it starts never reaches the module", async () => {
    expect(await outcome("abortedBefore")).toEqual(["core/cancelled", []]);
  });

  test("a new session cancels the one before and gets its own callback", async () => {
    expect(await outcome("replaced")).toEqual(["core/cancelled", "dev.nsh.demo://done?code=fake"]);
  });
});

describe("secure persistence", () => {
  test("without a keyring the session stays in memory", async () => {
    expect(await outcome("noKeyring")).toEqual([true, "fake-session", null, ["firebase.auth.secureSet"]]);
  });

  test("with a keyring the session goes through the secure store", async () => {
    expect(await outcome("keyring")).toEqual([false, "fake-session", null]);
  });

  test("an access group reads the session shared in it", async () => {
    expect(await outcome("accessGroup")).toEqual(["own session", "shared session", "core/unavailable", "shared session"]);
  });

  test("a keyring that fails is not mistaken for a missing one", async () => {
    expect(await outcome("brokenKeyring")).toEqual(["core/host-error", false]);
  });
});

describe("native sign-in sheets", () => {
  test("an Apple sheet signs in with its identity token and a nonce", async () => {
    const { app, value } = await run("apple");
    const [uid, calls, nonce, credential] = value as [string, string[], string, Record<string, unknown>];
    expect([uid, calls]).toEqual(["uid-native", ["firebase.auth.appleSignIn"]]);
    expect(nonce.length).toBe(64);
    expect(credential.authorizationCode).toBe("apple-code");
    const [body] = idpBodies(app);
    expect(body.postBody).toContain("id_token=apple-id-token");
    expect(body.postBody).toContain("providerId=apple.com");
    expect(body.postBody).toContain(`nonce=${nonce}`);
    expect(decodeURIComponent(body.postBody)).toContain('"firstName":"Ada","lastName":"Lovelace"');
  });

  test("the Apple authorization code stays on the credential of the reply", async () => {
    const reply = { ...network[IDP].body, providerId: "apple.com", oauthIdToken: "apple-id-token" };
    const { value } = await run("apple", { ...network, [IDP]: { body: reply } });
    const [, , , credential] = value as [string, string[], string, Record<string, unknown>];
    expect(credential.authorizationCode).toBe("apple-code");
  });

  test("a provider without a sheet signs in through the browser", async () => {
    const { app, value } = await run("github");
    const [uid, asked] = value as [string, Record<string, unknown>];
    expect(uid).toBe("uid-native");
    expect([asked.providerId, asked.appId, asked.bundleId, asked.authDomain, asked.scopes, asked.emulator]).toEqual([
      "github.com",
      "1:123456789012:ios:abc123def456",
      "dev.nsh.demo",
      "demo-nsh.firebaseapp.com",
      ["read:user"],
      "127.0.0.1:19099",
    ]);
    const [body] = idpBodies(app);
    expect(body.sessionId).toBe("fake-session");
    expect(body.requestUri).toContain("code=fake");
  });

  test("Apple without a sheet and Facebook are refused before a browser opens", async () => {
    expect(await outcome("noSheets")).toEqual([["core/unavailable", true], ["core/unavailable", true], []]);
  });

  test("phone verification runs on the app of the auth that asked", async () => {
    expect(await outcome("phone")).toEqual(["second-app"]);
  });

  test("a Google sheet without a client id is refused before it opens", async () => {
    expect(await outcome("googleWithoutClientId")).toEqual(["auth/invalid-argument", []]);
  });

  test("a Google sheet signs in with the ID token it returns", async () => {
    const { app, value } = await run("googleWithClientId");
    expect(value).toEqual(["uid-native", ["firebase.auth.googleSignIn"]]);
    expect(idpBodies(app)[0].postBody).toContain("id_token=google-id-token");
  });
});
