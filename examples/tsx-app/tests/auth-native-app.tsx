import { mount, signal, Storage, Text, View } from "nsh";
import {
  AppleAuthProvider,
  getAuth,
  GoogleAuthProvider,
  openSession,
  SecureStore,
  signInWithPopup,
} from "nsh-firebase/auth";
import { demoOptions, FirebaseError, type FirebaseNativeModule, initializeApp, useNative } from "nsh-firebase/core";

type Handler = (args: Record<string, string>) => Promise<unknown>;

const SESSION = { url: "https://accounts.example.test/authorize?state=fake", callbackScheme: "dev.nsh.demo" };
const RETURNED = "dev.nsh.demo://done?code=fake";
const KEY = "nsh.firebase.auth.[DEFAULT]";

const line = signal("running");
const auth = getAuth(initializeApp(demoOptions()));
const never: Handler = () => new Promise(() => {});
const coded = (code: string) => new Error(`nshfb2:${JSON.stringify({ code, message: "refused" })}`);

function native(handlers: Record<string, Handler>): string[] {
  const calls: string[] = [];
  const module: FirebaseNativeModule = {
    available: () => true,
    capabilities: () =>
      JSON.stringify({
        protocol: 2,
        platform: "ios",
        products: [],
        features: ["auth-ui", "session", "secure-store"],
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
    const calls = native({
      "firebase.auth.appleSignIn": async () => ({ idToken: "apple-id-token", fullName: "Ada Lovelace" }),
    });
    const result = await signInWithPopup(auth, new AppleAuthProvider());
    return [result.user.uid, calls];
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
