import { demoOptions, initializeApp, nativeCall, useNative } from "nsh-firebase";
import { type AI, getAI, getGenerativeModel } from "nsh-firebase/ai";
import { CollectorTransport, getAnalytics, QueuedAnalytics } from "nsh-firebase/analytics";
import { AppCheck, MemoryStore as AppCheckStore } from "nsh-firebase/app-check";
import { getAppDistribution } from "nsh-firebase/app-distribution";
import { Auth, MemoryStore as AuthStore } from "nsh-firebase/auth";
import { getCrashlytics } from "nsh-firebase/crashlytics";
import { connectDataConnectEmulator, getDataConnect } from "nsh-firebase/data-connect";
import { getDatabase } from "nsh-firebase/database";
import { firestore } from "nsh-firebase/firestore";
import { Functions } from "nsh-firebase/functions";
import { getInAppMessaging } from "nsh-firebase/in-app-messaging";
import {
  encodeInstallation,
  Installations,
  MemoryStore as InstallationsStore,
  storeKey,
} from "nsh-firebase/installations";
import { getMessaging } from "nsh-firebase/messaging";
import { instrumentFetch, Monitor } from "nsh-firebase/monitor";
import { createPerfmon } from "nsh-firebase/perf";
import { getPhoneNumberVerification } from "nsh-firebase/phone-number-verification";
import { getRemoteConfig } from "nsh-firebase/remote-config";
import { FirebaseStorage } from "nsh-firebase/storage";
import { getVertexAI } from "nsh-firebase/vertexai";

const STUB = "http://127.0.0.1:18742";
const AI_STUB = "http://127.0.0.1:18743";
const DATA_CONNECT_PORT = 19399;
const FID = "c0123456789abcdefghijk";

const app = initializeApp(demoOptions());
const signedOut = initializeApp(demoOptions(), "signed-out");

function equal(actual: unknown, wanted: unknown): void {
  if (JSON.stringify(actual) !== JSON.stringify(wanted)) {
    throw new Error(`answered ${JSON.stringify(actual)}`);
  }
}

async function generate(ai: AI): Promise<void> {
  const model = getGenerativeModel(ai, { model: "smoke" }, { baseUrl: AI_STUB });
  equal((await model.generateContent("smoke")).response.text(), "pong");
}

export const probes: Record<string, () => unknown> = {
  ai: () => generate(getAI(signedOut)),
  analytics: async () => {
    const analytics = getAnalytics(app, { transport: new CollectorTransport(STUB) });
    if (!(analytics instanceof QueuedAnalytics)) throw new Error("not the queued client");
    const delivered = new Promise<void>((resolve) => {
      analytics.onSend = () => {
        if (analytics.pending === 0) resolve();
      };
    });
    await analytics.logEvent("smoke");
    await analytics.flush();
    if (analytics.pending > 0) await delivered;
    equal(analytics.pending, 0);
  },
  "app-check": async () => {
    const options = { debugToken: "smoke", baseUrl: STUB };
    const { token } = await new AppCheck(app, options, new AppCheckStore()).getToken({ debug: true });
    equal(token, "smoke-token");
  },
  "app-check.attest": () => new AppCheck(app, {}, new AppCheckStore()).getToken(),
  "app-check.native": () => nativeCall("firebase.appCheck.getToken", { debug: true }),
  "app-distribution": () => getAppDistribution(app).checkForUpdate(),
  auth: async () => equal((await new Auth(app, new AuthStore()).signInAnonymously()).uid, "smoke-user"),
  crashlytics: () => getCrashlytics().log("smoke"),
  "data-connect": async () => {
    const connect = getDataConnect({ connector: "smoke", location: "smoke", service: "smoke" }, signedOut);
    connectDataConnectEmulator(connect, "127.0.0.1", DATA_CONNECT_PORT, { automaticHostMapping: false });
    equal((await connect.executeQuery("smoke")).data, { pong: true });
    equal((await connect.executeMutation("smoke")).data, { pong: true });
  },
  database: async () => equal(await getDatabase(signedOut).ref("smoke").get(), { ok: true }),
  "database.listen": async () => {
    let dropped = false;
    let settle: (value: unknown) => void = () => {};
    const reconnected = new Promise<unknown>((resolve) => {
      settle = resolve;
    });
    const handle = getDatabase(signedOut).ref("live").listen((value, status) => {
      if (status === "reconnecting") dropped = true;
      if (status === "revoked") settle(status);
      if (status === "live" && dropped) settle(value);
    });
    try {
      equal(await reconnected, { ok: true });
    } finally {
      handle.off();
    }
  },
  firestore: async () => equal((await firestore(app).getDoc("smoke/doc")).data, { ok: true }),
  functions: async () => equal(await new Functions(app).call("ping"), { pong: true }),
  "in-app-messaging": () => getInAppMessaging(app).triggerEvent("smoke"),
  installations: async () => {
    const store = new InstallationsStore();
    store.seed({ [storeKey(app.name)]: encodeInstallation({ fid: FID, refreshToken: "smoke" }) });
    equal(await new Installations(app, store).getId(), FID);
  },
  messaging: () => getMessaging().token(),
  "messaging.on": () => getMessaging().on("message", () => {})(),
  monitor: async () => {
    const monitor = new Monitor();
    await instrumentFetch(monitor)(`${STUB}/smoke`);
    equal(monitor.events().length, 1);
  },
  perf: async () => {
    const trace = await createPerfmon({ tier: app.tier }).startTrace("smoke");
    equal((await trace.stop()).name, "smoke");
  },
  "phone-number-verification": () => getPhoneNumberVerification(app).verifiedNumber(),
  "remote-config": async () => {
    const config = getRemoteConfig(app, { forcePure: true });
    await config.setDefaults({ greeting: "hello" });
    equal(await config.getString("greeting"), "hello");
  },
  storage: async () => equal((await new FirebaseStorage(app).ref("smoke.bin").getMetadata()).name, "smoke.bin"),
  vertexai: () => generate(getVertexAI(signedOut)),
};

export async function lateNative(): Promise<void> {
  useNative({
    available: () => true,
    capabilities: () => JSON.stringify({ protocol: 2, products: ["messaging"], features: [] }),
    call: async () => JSON.stringify({ configured: true, token: "late" }),
    listen: () => () => {},
  });
  equal((await nativeCall("firebase.messaging.token", {})).token, "late");
}
