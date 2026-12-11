import { AppCheck, DebugProvider, MemoryStore, NativeProvider } from "nsh-firebase/app-check";
import { demoOptions, type FirebaseApp, initializeApp } from "nsh-firebase/core";
import { mountContract } from "./runner.app";

const app = initializeApp(demoOptions());
const secondary = initializeApp(demoOptions(), "secondary");

const client = (owner: FirebaseApp) => new AppCheck(owner, {}, new MemoryStore());

let attested: AppCheck | null = null;

async function attestedClient(): Promise<AppCheck> {
  if (attested) return attested;
  const fresh = client(app);
  await fresh.activate({ provider: new NativeProvider("appAttest"), isTokenAutoRefreshEnabled: false });
  attested = fresh;
  return fresh;
}

mountContract([
  {
    name: "firebase.appCheck.activate",
    vector: 1,
    run: () => client(app).activate({ provider: new DebugProvider(), isTokenAutoRefreshEnabled: true }),
  },
  {
    name: "firebase.appCheck.getToken",
    vector: 1,
    run: async () => (await attestedClient()).getToken(),
  },
  {
    name: "firebase.appCheck.setAutoRefresh",
    run: () => client(secondary).setTokenAutoRefreshEnabled(true),
  },
  {
    name: "firebase.appCheck.setAutoRefresh",
    vector: 1,
    run: () => client(app).setTokenAutoRefreshEnabled(true),
  },
]);
