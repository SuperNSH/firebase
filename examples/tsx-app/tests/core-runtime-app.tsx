import { host, mount, signal, Text } from "nsh";
import {
  createTier,
  deleteApp,
  demoOptions,
  type FirebaseNativeModule,
  FirebaseError,
  getApps,
  initializeApp,
  isRunningInTestLab,
  nativeCall,
  nativeCallOr,
  nativeOn,
  onLog,
  requestText,
  SDK_VERSION,
  serviceUrl,
  toFirebaseError,
  useNative,
} from "nsh-firebase/core";

const TOKEN = "firebase.messaging.token";
const PRESS = "firebase.messaging.press";
const SECRET = "demo-nsh-fake-api-key";

interface Fake extends FirebaseNativeModule {
  calls: { name: string; args: unknown }[];
  emit(event: string, payload: unknown): void;
}

function fake(
  replies: Record<string, unknown>,
  capabilities: Record<string, unknown> = {},
): Fake {
  const listeners = new Set<(event: string, json: string) => void>();
  const calls: Fake["calls"] = [];
  return {
    calls,
    available: () => true,
    capabilities: () =>
      JSON.stringify({ protocol: 2, platform: "ios", sdkVersion: "0", products: ["messaging"], features: [], configured: false, ...capabilities }),
    call: (name, json) => {
      calls.push({ name, args: JSON.parse(json) });
      const reply = replies[name];
      if (reply instanceof Error) return Promise.reject(reply);
      if (reply instanceof Promise) return reply.then((value) => JSON.stringify(value));
      return Promise.resolve(JSON.stringify(reply ?? {}));
    },
    listen: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    emit: (event, payload) => {
      for (const listener of listeners) listener(event, JSON.stringify(payload));
    },
  };
}

async function codeOf(work: Promise<unknown>): Promise<string> {
  try {
    return `ok ${JSON.stringify(await work)}`;
  } catch (error) {
    return error instanceof FirebaseError ? error.code : `not a FirebaseError: ${error}`;
  }
}

const token = () => codeOf(nativeCall(TOKEN, {}));

const SCENARIOS: Record<string, () => Promise<unknown>> = {
  never: async () => {
    const off = nativeOn(PRESS, () => {});
    off();
    return [await token(), await isRunningInTestLab()];
  },

  late: async () => {
    const before = await token();
    useNative(fake({ [TOKEN]: { token: "module" } }));
    return [before, await token()];
  },

  twice: async () => {
    const first = fake({ [TOKEN]: { token: "first" } });
    const second = fake({ [TOKEN]: { token: "second" } });
    const heard: string[] = [];
    useNative(first);
    nativeOn(PRESS, (payload) => heard.push(payload.id));
    useNative(second);
    first.emit(PRESS, { id: "first" });
    second.emit(PRESS, { id: "second" });
    return [await token(), heard, first.calls.length];
  },

  broken: async () => {
    const refuse = () => {
      throw new Error("no native code");
    };
    useNative({ available: refuse, capabilities: refuse, call: refuse, listen: refuse });
    return token();
  },

  legacy: async () => [
    await token(),
    await codeOf(nativeCall("firebase.messaging.deleteToken", {})),
    await codeOf(nativeCallOr("firebase.installations.getId", {}, async () => "pure")),
    await codeOf(nativeCallOr("firebase.remote-config.activate", {}, async () => "pure")),
  ],

  listed: async () => [
    await token(),
    await codeOf(nativeCall("firebase.installations.getId", {})),
    await codeOf(nativeCall("firebase.installations.getToken", {})),
    await codeOf(nativeCallOr("firebase.messaging.token", {}, async () => "pure")),
  ],

  silent: async () => {
    const started = Date.now();
    const code = await token();
    return [code, Date.now() - started >= 1000, Date.now() - started < 5000];
  },

  queue: async () => {
    const native = fake({});
    useNative(native);
    for (let n = 0; n < 105; n += 1) native.emit(PRESS, { id: String(n) });
    const first: string[] = [];
    const second: string[] = [];
    nativeOn(PRESS, (payload) => first.push(payload.id));
    await Promise.resolve();
    nativeOn(PRESS, (payload) => second.push(payload.id));
    await Promise.resolve();
    native.emit(PRESS, { id: "live" });
    return [first.length, first[0], first.at(-1), second];
  },

  thrower: async () => {
    const native = fake({});
    const heard: string[] = [];
    useNative(native);
    nativeOn(PRESS, () => {
      throw new Error("user code");
    });
    nativeOn(PRESS, (payload) => heard.push(payload.id));
    native.emit(PRESS, { id: "one" });
    return heard;
  },

  deadline: async () => {
    let answer: (value: unknown) => void = () => {};
    useNative(fake({ [TOKEN]: new Promise((resolve) => (answer = resolve)) }));
    const code = await codeOf(nativeCall(TOKEN, {}, { timeoutMs: 500 }));
    answer({ token: "late" });
    await Promise.resolve();
    return code;
  },

  cancel: async () => {
    useNative(fake({ [TOKEN]: new Promise(() => {}) }));
    const controller = new AbortController();
    const pending = codeOf(nativeCall(TOKEN, {}, { signal: controller.signal }));
    controller.abort();
    return [await pending, await codeOf(nativeCall(TOKEN, {}, { signal: controller.signal }))];
  },

  reply: async () => {
    useNative(fake({ [TOKEN]: { tokan: "x" } }));
    const missing = await token();
    useNative(fake({ [TOKEN]: new Error('nshfb2:{"code":"messaging/token-failed","message":"no"}') }));
    return [missing, await token()];
  },

  configure: async () => {
    const native = fake({ [TOKEN]: { token: "module" }, "firebase.core.configure": { configured: true } });
    initializeApp({ ...demoOptions(), messagingSenderId: "000000000000" }, { automaticDataCollectionEnabled: false });
    useNative(native);
    await token();
    return native.calls;
  },

  reconfigure: async () => {
    const native = fake({});
    useNative(native);
    await deleteApp(initializeApp(demoOptions()));
    initializeApp({ ...demoOptions(), projectId: "demo-nsh-other" });
    await token();
    return native.calls
      .filter((call) => call.name === "firebase.core.configure")
      .map((call) => (call.args as { options: { projectId: string } }).options.projectId);
  },

  helpers: async () => {
    const native = fake({}, { products: [], features: ["secure-store"] });
    initializeApp(demoOptions());
    useNative(native);
    await codeOf(nativeCall("firebase.auth.secureGet", { key: "k" }));
    return native.calls.map((call) => call.name);
  },

  tier: async () => {
    const controller = new AbortController();
    const pending = codeOf(createTier().call(TOKEN, {}, { signal: controller.signal }));
    controller.abort();
    return pending;
  },

  stuck: async () => {
    const app = initializeApp(demoOptions());
    const never = () => new Promise<string>(() => {});
    app.setAuthTokenProvider(never);
    app.setAppCheckTokenProvider(never);
    return Promise.all([
      codeOf(app.authToken()),
      codeOf(app.appCheckToken()),
      codeOf(app.appCheckToken({ limitedUse: true })),
    ]);
  },

  signedOut: async () => {
    const app = initializeApp(demoOptions());
    const answers = ["first", "second"];
    let release = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    app.setAuthTokenProvider(async () => {
      const answer = answers.shift() ?? "third";
      await gate;
      return answer;
    });
    const before = app.authToken();
    await Promise.resolve();
    app.notifyAuthTokenChanged(null);
    const after = app.authToken();
    release();
    return Promise.all([before, after]);
  },

  hostHeaders: async () => {
    const headers = await initializeApp(demoOptions()).requestHeaders();
    return headers["X-Ios-Bundle-Identifier"] ?? "none";
  },

  patient: () => codeOf(requestText("http://127.0.0.1:19000/slow").then((response) => response.text)),

  insideWords: async () =>
    [
      `POST /v1/accounts:signUp?key=AIza${"0".repeat(35)} failed`,
      "idToken=eyJhbGci.eyJzdWIi.sig&x=1",
      "(Bearer abc.def",
    ].map((text) => new FirebaseError("core/network", text).message),

  app: async () => {
    const app = initializeApp(demoOptions());
    const same = initializeApp(demoOptions()) === app;
    const duplicate = await codeOf(
      (async () => initializeApp({ ...demoOptions(), appId: "1:111111111111:web:other" }))(),
    );
    const disposed: string[] = [];
    app.onDelete(() => {
      disposed.push("kept");
    });
    app.onDelete(() => {
      disposed.push("dropped");
    })();
    const before = getApps().length;
    await deleteApp(app);
    const deleted = await codeOf(app.authToken());
    return [same, duplicate, before, getApps().length, disposed, deleted, initializeApp(demoOptions()) === app];
  },

  tokens: async () => {
    const app = initializeApp(demoOptions());
    const heard: (string | null)[] = [];
    let minted = 0;
    const none = await app.authToken();
    app.setAuthTokenProvider(async (forced) => {
      minted += 1;
      await Promise.resolve();
      return `token-${minted}-${forced}`;
    });
    const shared = await Promise.all([app.authToken(true), app.authToken(true), app.authToken()]);
    const next = await app.authToken();
    const off = app.onAuthTokenChanged((value) => heard.push(value));
    app.notifyAuthTokenChanged("a");
    off();
    app.notifyAuthTokenChanged("b");
    let checks = 0;
    app.setAppCheckTokenProvider(async ({ limitedUse }) => `check-${(checks += 1)}-${limitedUse === true}`);
    const limited = await Promise.all([
      app.appCheckToken({ limitedUse: true }),
      app.appCheckToken({ limitedUse: true }),
    ]);
    return [none, shared, next, heard, limited];
  },

  headers: async () => {
    const app = initializeApp(demoOptions());
    const bare = await app.requestHeaders();
    useNative(fake({}, { platform: "android", applicationId: "dev.nsh.demo", signingSha1: "00" }));
    app.setAuthTokenProvider(async () => "id-token");
    app.setAppCheckTokenProvider(async () => {
      throw new Error("no attestation");
    });
    const android = await app.requestHeaders({ auth: "Bearer" });
    app.setAppCheckTokenProvider(async () => "check");
    useNative(fake({}, { applicationId: "dev.nsh.demo" }));
    return [
      bare["X-Goog-Api-Client"] === `gl-nsh/ fire/${SDK_VERSION}`,
      android,
      await app.requestHeaders({ auth: "Firebase" }),
    ];
  },

  secrets: async () => {
    const entries: string[] = [];
    onLog((entry) => entries.push(entry.message));
    const refused = await requestText(`https://denied.example.test/v1?key=${SECRET}`).catch((error) => error);
    useNative(fake({ [TOKEN]: new Error(`bad https://a.test/?auth=${SECRET}`) }));
    const native = await nativeCall(TOKEN, {}).catch((error) => error);
    const direct = new FirebaseError("core/network", `Authorization: Bearer ${SECRET}`);
    const jwt = toFirebaseError(new Error("token eyJhbGciOiJub25lIn0.eyJzdWIiOiIxIn0.c2ln"));
    const all = [refused, native, direct, jwt].map((error: FirebaseError) => error.message).concat(entries).join(" ");
    return [(refused as FirebaseError).code, all.includes(SECRET), all.includes("eyJ")];
  },

  requests: async () => {
    const controller = new AbortController();
    const slow = "http://127.0.0.1:19000/slow";
    const aborted = codeOf(requestText(slow, { signal: controller.signal }));
    controller.abort();
    const answered = await requestText("http://127.0.0.1:19000/fast");
    return [await codeOf(requestText(slow, { timeoutMs: 500 })), await aborted, answered.status];
  },

  endpoints: async () => {
    const production = { apiKey: SECRET, appId: "1:0:web:0", projectId: "demo-nsh" };
    const app = initializeApp(demoOptions());
    app.connectEmulator("functions", { port: 15001 });
    const kept = initializeApp({ ...production, emulator: { keepLoopback: true } }, "kept");
    kept.connectEmulator("auth", { port: 1 });
    return [
      serviceUrl(production, "identityToolkit"),
      serviceUrl(production, "secureToken"),
      serviceUrl(production, "database"),
      serviceUrl(production, "functions", "europe-west1"),
      app.serviceUrl("identityToolkit"),
      app.serviceUrl("functions"),
      kept.serviceUrl("secureToken"),
    ];
  },
};

const line = signal("running");

mount(() => <Text testID="result">{line()}</Text>);

const scenario = SCENARIOS[String(host.params.scenario)];
(scenario ? scenario() : Promise.reject(new Error("no such scenario"))).then(
  (value) => line.set(JSON.stringify(value)),
  (error) => line.set(JSON.stringify(`threw ${error}`)),
);
