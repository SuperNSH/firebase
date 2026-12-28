import { mount, signal, Storage, Text, View } from "nsh";
import {
  AppleAuthProvider,
  FacebookAuthProvider,
  getAuth,
  GithubAuthProvider,
  GoogleAuthProvider,
  OAuthProvider,
  openSession,
  SecureStore,
  signInWithPhoneNumber,
  signInWithPopup,
} from "nsh-firebase/auth";
import { demoOptions, FirebaseError, type FirebaseNativeModule, initializeApp, useNative } from "nsh-firebase/core";

type Handler = (args: Record<string, string>) => Promise<unknown>;

const SESSION = { url: "https://accounts.example.test/authorize?state=fake", callbackScheme: "dev.nsh.demo" };
const RETURNED = "dev.nsh.demo://done?code=fake";
const KEY = "nsh.firebase.auth.[DEFAULT]";
const APPLE_APP = "1:123456789012:ios:abc123def456";
const HANDLER = "https://demo-nsh.firebaseapp.com/__/auth/handler?providerId=github.com&code=fake";

const line = signal("running");
const auth = getAuth(initializeApp(demoOptions()));
const never: Handler = () => new Promise(() => {});
const coded = (code: string) => new Error(`nshfb2:${JSON.stringify({ code, message: "refused" })}`);

function native(handlers: Record<string, Handler>, features = ["auth-ui", "session", "secure-store"]): string[] {
  const calls: string[] = [];
  const module: FirebaseNativeModule = {
    available: () => true,
    capabilities: () =>
      JSON.stringify({
        protocol: 2,
        platform: "ios",
        products: [],
        features,
        applicationId: "dev.nsh.demo",
        configured: true,
      }),
    call: async (name, json) => {
      calls.push(name);
      const handler = handlers[name];
      if (!handler) throw coded("core/unavailable");
      return JSON.stringify(await handler(JSON.parse(json)));
    },
    listen: () => () => {},
  };
  useNative(module);
  return calls;
}

async function codeOf(work: Promise<unknown>): Promise<string> {
  try {
    await work;
    return "resolved";
  } catch (error) {
    return error instanceof FirebaseError ? error.code : String(error);
  }
}

function keyring(): Record<string, Handler> {
  const kept = new Map<string, string>();
  return {
    "firebase.auth.secureSet": async ({ key, value }) => {
      kept.set(key, value);
      return {};
    },
    "firebase.auth.secureGet": async ({ key }) => ({ value: kept.get(key) ?? null }),
    "firebase.auth.secureDelete": async ({ key }) => {
      kept.delete(key);
      return {};
    },
  };
}

async function roundTrip(store: SecureStore): Promise<unknown[]> {
  await store.set(KEY, "fake-session");
  const kept = await store.get(KEY);
  await store.remove(KEY);
  return [store.memoryOnly, kept, await store.get(KEY)];
}

const scenarios: Record<string, () => Promise<unknown>> = {
  async deadline() {
    native({ "firebase.auth.openSession": never });
    return codeOf(openSession(SESSION, { timeoutMs: 50 }));
  },

  async abort() {
    native({ "firebase.auth.openSession": never });
    const controller = new AbortController();
    const outcome = codeOf(openSession(SESSION, { signal: controller.signal }));
    controller.abort();
    return outcome;
  },

  async abortedBefore() {
    const calls = native({ "firebase.auth.openSession": never });
    const controller = new AbortController();
    controller.abort();
    return [await codeOf(openSession(SESSION, { signal: controller.signal })), calls];
  },

  async replaced() {
    let opened = 0;
    native({
      "firebase.auth.openSession": () => {
        opened += 1;
        return opened === 1 ? new Promise(() => {}) : Promise.resolve({ url: RETURNED });
      },
    });
    const first = codeOf(openSession(SESSION, { timeoutMs: 60_000 }));
    const second = openSession(SESSION, { timeoutMs: 60_000 });
    return [await first, (await second).url];
  },

  async noKeyring() {
    const calls = native({});
    const store = new SecureStore();
    return [...(await roundTrip(store)), calls];
  },

  async keyring() {
    native(keyring());
    return roundTrip(new SecureStore());
  },

  async accessGroup() {
    native({
      "firebase.auth.secureGet": async ({ accessGroup }) => {
        if (accessGroup === "TEAM.other") throw coded("core/unavailable");
        return { value: accessGroup === "TEAM.shared" ? "shared session" : "own session" };
      },
    });
    const store = new SecureStore();
    const own = await store.get(KEY);
    await store.setAccessGroup("TEAM.shared");
    const shared = await store.get(KEY);
    const refused = await codeOf(store.setAccessGroup("TEAM.other"));
    return [own, shared, refused, await store.get(KEY)];
  },

  async brokenKeyring() {
    native({ "firebase.auth.secureGet": () => Promise.reject(coded("core/host-error")) });
    const store = new SecureStore();
    return [await codeOf(store.get(KEY)), store.memoryOnly];
  },

  async apple() {
    let nonce = "";
    const calls = native({
      "firebase.auth.appleSignIn": async (args) => {
        nonce = args.nonce ?? "";
        return {
          idToken: "apple-id-token",
          authorizationCode: "apple-code",
          fullName: "Ada Lovelace",
          givenName: "Ada",
          familyName: "Lovelace",
        };
      },
    });
    const result = await signInWithPopup(auth, new AppleAuthProvider());
    const credential = OAuthProvider.credentialFromResult(result);
    return [result.user.uid, calls, nonce, credential?.toJSON() ?? null];
  },

  async github() {
    let asked: unknown = null;
    native(
      {
        "firebase.auth.providerSignIn": async (args) => {
          asked = args;
          return { requestUri: HANDLER, sessionId: "fake-session" };
        },
      },
      ["session"],
    );
    const app = initializeApp({ ...demoOptions(), appId: APPLE_APP }, "browser-provider");
    const result = await signInWithPopup(getAuth(app), new GithubAuthProvider().addScope("read:user"));
    return [result.user.uid, asked];
  },

  async noSheets() {
    const calls = native({}, ["session"]);
    const refusal = async (work: Promise<unknown>) => {
      try {
        await work;
        return "resolved";
      } catch (error) {
        return error instanceof FirebaseError ? [error.code, error.message.includes("not supported")] : String(error);
      }
    };
    return [
      await refusal(signInWithPopup(auth, new AppleAuthProvider())),
      await refusal(signInWithPopup(auth, new FacebookAuthProvider())),
      calls,
    ];
  },

  async phone() {
    const apps: unknown[] = [];
    native(
      {
        "firebase.auth.verifyPhone": async (args) => {
          apps.push(args.app);
          return { verificationId: "fake-verification" };
        },
      },
      ["phone-auth"],
    );
    const app = initializeApp({ apiKey: "fake-key", appId: APPLE_APP, projectId: "demo-nsh" }, "second-app");
    await signInWithPhoneNumber(getAuth(app), "+15555550100");
    return apps;
  },

  async googleWithoutClientId() {
    const calls = native({ "firebase.auth.googleSignIn": async () => ({ idToken: "google-id-token" }) });
    return [await codeOf(signInWithPopup(auth, new GoogleAuthProvider())), calls];
  },

  async googleWithClientId() {
    const calls = native({ "firebase.auth.googleSignIn": async () => ({ idToken: "google-id-token" }) });
    const provider = new GoogleAuthProvider().setCustomParameters({ client_id: "fake-web-client" });
    const result = await signInWithPopup(auth, provider);
    return [result.user.uid, calls];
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
