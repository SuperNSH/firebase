import { FirebaseNative } from "nsh-firebase-native";
import { SecureStore } from "nsh-firebase/auth";
import { useNative } from "nsh-firebase/core";
import { ask, outcome, type Outcome } from "./call";

const LIMIT_MS = 20_000;
const SHOWN_MS = 1_500;
const CLAIMED = { url: "https://example.com/nsh-probe", callbackScheme: "nshfb-native" };
const UNCLAIMED = { url: "https://example.com/nsh-probe", callbackScheme: "nshfb-unclaimed" };
const KEY = "nsh.firebase.auth.probe";

const settle = (ms: number) => new Promise((done) => setTimeout(done, ms));

function bounded(work: Promise<Outcome>): Promise<Outcome> {
  const hung = new Promise<Outcome>((done) => setTimeout(() => done({ code: "probe/hung" }), LIMIT_MS));
  return Promise.race([work, hung]);
}

async function close(): Promise<void> {
  await settle(SHOWN_MS);
  await outcome(() => FirebaseNative.call("firebase.auth.closeSession", "{}"));
}

async function closed(args: typeof CLAIMED): Promise<Outcome> {
  const session = bounded(ask("firebase.auth.openSession", args));
  await close();
  return session;
}

async function replaced(): Promise<{ first: Outcome; second: Outcome }> {
  const first = bounded(ask("firebase.auth.openSession", CLAIMED));
  await settle(SHOWN_MS);
  const second = bounded(ask("firebase.auth.openSession", CLAIMED));
  const firstOutcome = await first;
  await close();
  return { first: firstOutcome, second: await second };
}

async function persistence() {
  useNative(FirebaseNative);
  const store = new SecureStore();
  const set = await outcome(async () => {
    await store.set(KEY, "kept");
    return "stored";
  });
  const get = await outcome(() => store.get(KEY));
  const removed = await outcome(async () => {
    await store.remove(KEY);
    return "removed";
  });
  const gone = await outcome(() => store.get(KEY));
  return { set, get, removed, gone, memoryOnly: store.memoryOnly };
}

export async function authNative() {
  const { features = [] } = JSON.parse(FirebaseNative.capabilities()) as { features?: string[] };
  const unclaimed = await closed(UNCLAIMED);
  await settle(SHOWN_MS);
  const cancelled = await closed(CLAIMED);
  await settle(SHOWN_MS);
  return {
    features: features.filter((name) => ["auth-ui", "phone-auth", "session", "secure-store"].includes(name)).sort(),
    unclaimed,
    cancelled,
    replaced: await replaced(),
    persistence: await persistence(),
  };
}
