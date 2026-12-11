import { mount, signal, Text, View } from "nsh";
import schedule from "../../../contract/engine-vectors/app-check/schedule.json";
import {
  AppCheck,
  type AppCheckProvider,
  CustomProvider,
  DebugProvider,
  getAppCheck,
  getLimitedUseToken,
  getToken,
  initializeAppCheck,
  type KeyValueStore,
  MemoryStore,
  NativeProvider,
  onTokenChanged,
  type PlatformProviderOptions,
  ReactNativeFirebaseAppCheckProvider,
  ReCaptchaEnterpriseProvider,
  ReCaptchaV3Provider,
  setTokenAutoRefreshEnabled,
  storeKey,
} from "nsh-firebase/app-check";
import {
  deleteApp,
  demoOptions,
  type FirebaseApp,
  FirebaseError,
  type FirebaseNativeModule,
  initializeApp,
  onLog,
  setLogLevel,
  useNative,
} from "nsh-firebase/core";

const BASE = "http://127.0.0.1:19191/v1";
const HOUR = 3_600_000;
const SHORT = 20_000;
const PAST_REFRESH = 45_000;
const TTLS_MS = schedule.refresh.map(({ ttlMs }) => ttlMs);
const SECRET = "demo-nsh-fake-attestation-secret";

const line = signal("running");
const show = (value: unknown) => line.set(JSON.stringify(value));

async function codeOf(work: () => unknown): Promise<string> {
  try {
    const value = await work();
    return `ok ${(value as { token?: string } | undefined)?.token ?? ""}`;
  } catch (error) {
    return error instanceof FirebaseError ? error.code : `not a FirebaseError: ${error}`;
  }
}

function counted(ttlMs = HOUR) {
  const asked: boolean[] = [];
  const provider = new CustomProvider({
    getToken: async ({ limitedUse }) => {
      asked.push(limitedUse);
      const token = `token-${asked.length}`;
      await new Promise((resolve) => setTimeout(resolve, 10));
      return { token, expireTimeMillis: Date.now() + ttlMs };
    },
  });
  return { provider, asked };
}

function fake(replies: Record<string, unknown>, capabilities: Record<string, unknown> = {}) {
  const calls: { name: string; args: unknown }[] = [];
  let heard: (event: string, json: string) => void = () => {};
  const module: FirebaseNativeModule = {
    available: () => true,
    capabilities: () =>
      JSON.stringify({ protocol: 2, platform: "ios", products: ["appCheck"], features: [], configured: true, ...capabilities }),
    call: (name, json) => {
      if (!name.startsWith("firebase.core.")) calls.push({ name, args: JSON.parse(json) });
      const reply = replies[name] ?? {};
      return reply instanceof Error ? Promise.reject(reply) : Promise.resolve(JSON.stringify(reply));
    },
    listen: (listener) => {
      heard = listener;
      return () => {};
    },
  };
  return { module, calls, emit: (event: string, payload: unknown) => heard(event, JSON.stringify(payload)) };
}

const GET_TOKEN = "firebase.appCheck.getToken";
const TOKEN_CHANGED = "firebase.appCheck.tokenChanged";
const DENIED: AppCheckProvider[] = [
  new NativeProvider("appAttest"),
  new NativeProvider("deviceCheck"),
  new NativeProvider("appAttestWithDeviceCheckFallback"),
  new NativeProvider("playIntegrity"),
  new ReCaptchaV3Provider("site-key"),
  new ReCaptchaEnterpriseProvider("site-key"),
  new ReactNativeFirebaseAppCheckProvider(),
];

const start = (app: FirebaseApp, provider: AppCheckProvider, isTokenAutoRefreshEnabled = false) =>
  initializeAppCheck(app, { provider, isTokenAutoRefreshEnabled, baseUrl: BASE });

const header = async (app: FirebaseApp) => (await app.requestHeaders())["X-Firebase-AppCheck"] ?? null;

function brokenStore(work: () => Promise<never>): KeyValueStore {
  return { get: work, set: work };
}

const SCENARIOS: Record<string, (app: FirebaseApp) => Promise<unknown>> = {
  inFlight: async (app) => {
    const { provider, asked } = counted();
    const appCheck = start(app, provider);
    const together = await Promise.all([getToken(appCheck), getToken(appCheck), app.appCheckToken(), header(app)]);
    const forced = await Promise.all([getToken(appCheck, true), getToken(appCheck, true)]);
    return [together.map((one) => (typeof one === "object" ? one?.token : one)), forced.map(({ token }) => token), asked.length];
  },

  limitedUse: async (app) => {
    const { provider, asked } = counted();
    const appCheck = start(app, provider);
    const first = await getToken(appCheck);
    const limited = await getLimitedUseToken(appCheck);
    const headers = await app.requestHeaders({ limitedUseAppCheck: true });
    return [first.token, limited.token, headers["X-Firebase-AppCheck"], (await getToken(appCheck)).token, asked];
  },

  header: async (app) => {
    const before = await header(app);
    start(app, counted().provider);
    return [before, await header(app), getAppCheck(app) === getAppCheck(app)];
  },

  desktop: async (app) => {
    const codes: string[] = [];
    for (const provider of DENIED) {
      const appCheck = start(app, provider);
      codes.push(await codeOf(() => getToken(appCheck)));
      codes.push(await codeOf(() => getLimitedUseToken(appCheck)));
      codes.push(await codeOf(() => appCheck.activate({ provider })));
      codes.push(String(await header(app)));
    }
    return [...new Set(codes)];
  },

  late: async (app) => {
    const appCheck = start(app, new NativeProvider("appAttest"));
    const before = await codeOf(() => getToken(appCheck));
    useNative(fake({ [GET_TOKEN]: { token: "attested" } }).module);
    return [before, await codeOf(() => getToken(appCheck)), await header(app)];
  },

  native: async (app) => {
    const native = fake({ [GET_TOKEN]: { token: "attested", expiresAtMs: 5 } });
    useNative(native.module);
    const heard: string[] = [];
    const appCheck = start(app, new NativeProvider("playIntegrity"), true);
    const off = onTokenChanged(appCheck, ({ token }) => heard.push(token));
    const token = await getToken(appCheck, true);
    await getLimitedUseToken(appCheck);
    await appCheck.setTokenAutoRefreshEnabled(false);
    native.emit(TOKEN_CHANGED, { app: "[DEFAULT]", token: "attested", expiresAtMs: 5 });
    native.emit(TOKEN_CHANGED, { app: "other", token: "other", expiresAtMs: 5 });
    native.emit(TOKEN_CHANGED, { app: "[DEFAULT]", token: "renewed", expiresAtMs: 6 });
    off();
    native.emit(TOKEN_CHANGED, { app: "[DEFAULT]", token: "unheard", expiresAtMs: 7 });
    return [token, heard, native.calls];
  },

  platform: async (app) => {
    const native = fake({ [GET_TOKEN]: { token: "attested" } });
    useNative(native.module);
    const options: PlatformProviderOptions = {
      apple: { provider: "appAttestWithDeviceCheckFallback" },
      android: {},
      web: { provider: "reCaptchaEnterprise", siteKey: "site-key" },
      windows: { provider: "debug", debugToken: "windows-debug" },
    };
    const code = await codeOf(() => getAppCheck(app).activate({ provider: { providerOptions: options } }));
    return [code, native.calls];
  },

  recaptcha: async (app) => {
    const native = fake({ "firebase.auth.recaptcha": { token: "claim" } }, { platform: "web", products: [], features: ["recaptcha"] });
    useNative(native.module);
    const appCheck = start(app, new ReCaptchaV3Provider("site-key"));
    const first = await codeOf(() => getToken(appCheck));
    const held = await codeOf(() => getToken(appCheck));
    await new Promise((resolve) => setTimeout(resolve, 1_100));
    const second = await codeOf(() => getToken(appCheck));
    const enterprise = start(app, new ReCaptchaEnterpriseProvider("site-key"));
    const third = await codeOf(() => getLimitedUseToken(enterprise));
    useNative(fake({ "firebase.auth.recaptcha": new Error('nshfb2:{"code":"auth/captcha-check-failed","message":"no"}') }, { products: [], features: ["recaptcha"] }).module);
    const refused = await codeOf(() => getLimitedUseToken(enterprise));
    return [first, held, second, third, refused, native.calls];
  },

  debug: async (app) => {
    const appCheck = start(app, new DebugProvider("demo-nsh-fake-debug-token"));
    const token = await codeOf(() => getToken(appCheck));
    const limited = await codeOf(() => getLimitedUseToken(appCheck));
    const unregistered = start(app, new DebugProvider());
    return [token, limited, await codeOf(() => getToken(unregistered, true))];
  },

  restricted: async (app) => {
    useNative(fake({}, { platform: "android", products: [], applicationId: "dev.nsh.demo", signingSha1: "00" }).module);
    return codeOf(() => getToken(start(app, new DebugProvider("demo-nsh-fake-debug-token"))));
  },

  stores: async (app) => {
    const answers: string[] = [];
    const broken = [
      brokenStore(() => Promise.reject(new Error(SECRET))),
      brokenStore(() => {
        throw new Error(SECRET);
      }),
      brokenStore(() => new Promise(() => {})),
    ];
    for (const store of broken) {
      const appCheck = new AppCheck(app, {}, store);
      await appCheck.activate({ provider: counted().provider });
      answers.push(await codeOf(() => appCheck.getToken()));
      answers.push(await codeOf(() => appCheck.getToken()));
    }
    return answers;
  },

  keyed: async (app) => {
    const store = new MemoryStore();
    const other = initializeApp({ ...demoOptions(), projectId: "demo-nsh-other" }, "other");
    const same = initializeApp(demoOptions(), "same");
    const tokens: string[] = [];
    for (const [owner, name] of [[app, "mine"], [other, "theirs"], [same, "unused"]] as const) {
      const appCheck = new AppCheck(owner, {}, store);
      const provider = { getToken: async () => ({ token: name, expireTimeMillis: Date.now() + HOUR }) };
      await appCheck.activate({ provider });
      tokens.push((await appCheck.getToken()).token);
    }
    const kept = await store.get(storeKey("demo-nsh-other", other.options.appId));
    return [tokens, kept?.includes("theirs")];
  },

  failures: async (app) => {
    const entries: string[] = [];
    onLog((entry) => entries.push(entry.message));
    const codes: string[] = [];
    const heard: string[] = [];
    const providers: (() => Promise<{ token: string; expireTimeMillis: number }>)[] = [
      () => Promise.reject(new Error(SECRET)),
      () => {
        throw new Error(SECRET);
      },
      () => Promise.reject(new FirebaseError("functions/internal", SECRET)),
      async () => ({ token: "", expireTimeMillis: 1 }),
      async () => ({ token: SECRET }) as never,
      () => new Promise(() => {}),
    ];
    for (const give of providers) {
      const appCheck = new AppCheck(app, {}, new MemoryStore());
      onTokenChanged(appCheck, { next: () => {}, error: (error) => heard.push(error.message) });
      await appCheck.activate({ provider: { getToken: give }, isTokenAutoRefreshEnabled: false });
      codes.push(await codeOf(() => appCheck.getToken()));
    }
    return [codes, heard.length, [...heard, ...entries].join().includes(SECRET)];
  },

  listeners: async (app) => {
    const heard: string[] = [];
    const appCheck = start(app, counted().provider);
    onTokenChanged(appCheck, () => {
      throw new Error("listener");
    });
    const off = onTokenChanged(appCheck, { next: ({ token }) => heard.push(token) });
    await getToken(appCheck);
    await getToken(appCheck);
    await getToken(appCheck, true);
    off();
    await getToken(appCheck, true);
    return heard;
  },

  replayed: async (app) => {
    const heard: string[] = [];
    const listen = (appCheck: AppCheck) => onTokenChanged(appCheck, ({ token }) => heard.push(token));
    const appCheck = start(app, counted().provider);
    await getToken(appCheck);
    listen(appCheck);
    listen(appCheck)();
    await getToken(appCheck);
    const expired = new AppCheck(app, {}, new MemoryStore());
    const provider = { getToken: async () => ({ token: "expired", expireTimeMillis: 0 }) };
    await expired.activate({ provider, isTokenAutoRefreshEnabled: false });
    await expired.getToken();
    listen(expired);
    await new Promise((resolve) => setTimeout(resolve, 100));
    return heard;
  },

  eager: async (app) => {
    const waiting = counted();
    const quiet = start(app, waiting.provider);
    await new Promise((resolve) => setTimeout(resolve, 1_000));
    const before = waiting.asked.length;
    await quiet.setTokenAutoRefreshEnabled(true);
    await new Promise((resolve) => setTimeout(resolve, 1_000));
    return [before, waiting.asked.length];
  },

  invalid: async (app) => [
    await codeOf(() => initializeAppCheck(app)),
    await codeOf(() => initializeAppCheck(app, { provider: {} as never })),
    await codeOf(() => new CustomProvider({} as never)),
    await codeOf(() => initializeAppCheck(app, { provider: new ReCaptchaV3Provider("") })),
    await codeOf(() => initializeAppCheck(app, { provider: { providerOptions: { apple: { provider: "playIntegrity" as never } } } })),
    await codeOf(() => getLimitedUseToken(getAppCheck(app))),
    await codeOf(() => getToken(getAppCheck(app))),
  ],

  deleted: async (app) => {
    const { provider, asked } = counted(SHORT);
    const appCheck = start(app, provider, true);
    await getToken(appCheck);
    await deleteApp(app);
    await new Promise((resolve) => setTimeout(resolve, PAST_REFRESH));
    return [await codeOf(() => getToken(appCheck)), await codeOf(() => initializeAppCheck(app, { provider })), asked.length];
  },

  replaced: async (app) => {
    const old = counted(SHORT);
    const first = new AppCheck(app, {}, new MemoryStore());
    await first.activate({ provider: old.provider, isTokenAutoRefreshEnabled: true });
    await first.getToken();
    const second = start(app, new CustomProvider({ getToken: async () => ({ token: "second", expireTimeMillis: 0 }) }));
    await new Promise((resolve) => setTimeout(resolve, PAST_REFRESH));
    return [await header(app), second === getAppCheck(app), old.asked.length];
  },

  collection: async () => {
    const app = initializeApp(demoOptions(), { name: "quiet", automaticDataCollectionEnabled: false });
    const native = fake({});
    useNative(native.module);
    await getAppCheck(app).activate({ provider: new NativeProvider("appAttest") });
    return native.calls;
  },
};

function waiting(app: FirebaseApp): void {
  let calls = 0;
  const provider = new CustomProvider({
    getToken: async () => {
      calls += 1;
      if (calls === 1) throw new Error("offline");
      return { token: `token-${calls}`, expireTimeMillis: Date.now() + HOUR };
    },
  });
  const heard: string[] = [];
  const say = (news: string) => {
    heard.push(news);
    line.set(heard.join(" "));
  };
  onTokenChanged(start(app, provider, true), ({ token }) => say(token), () => say("failed"));
}

function refreshing(app: FirebaseApp, failing: number, ttlMs = HOUR): void {
  let calls = 0;
  const provider = new CustomProvider({
    getToken: async () => {
      calls += 1;
      if (calls > 1 && calls <= 1 + failing) throw new Error("offline");
      return { token: `token-${calls}`, expireTimeMillis: Date.now() + ttlMs };
    },
  });
  const appCheck = start(app, provider, true);
  const heard: string[] = [];
  const say = (news: string) => {
    heard.push(news);
    line.set(heard.join(" "));
  };
  onTokenChanged(appCheck, ({ token }) => say(token), () => say("failed"));
  void getToken(appCheck);
  stopRefresh = () => setTokenAutoRefreshEnabled(appCheck, false);
}

let stopRefresh = () => {};

const app = initializeApp(demoOptions());
setLogLevel("silent");

const run = (name: string) =>
  SCENARIOS[name](app).then(show, (error) => show(`threw ${error}`));

const button = (id: string, onPress: () => void) => (
  <View testID={id} role="button" onPress={onPress}>
    <Text testID={`label-${id}`}>{id}</Text>
  </View>
);

mount(() => (
  <View class="flex-1">
    <Text testID="result">{line()}</Text>
    {Object.keys(SCENARIOS).map((name) => button(name, () => void run(name)))}
    {button("waiting", () => waiting(app))}
    {button("refreshing", () => refreshing(app, 0))}
    {button("refreshingOffline", () => refreshing(app, 2))}
    {TTLS_MS.map((ttlMs) => button(`ttl-${ttlMs}`, () => refreshing(app, 0, ttlMs)))}
    {button("stop", () => stopRefresh())}
  </View>
));
