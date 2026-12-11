import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getRemoteConfig } from "nsh-firebase/remote-config";
import type { CustomSignals, RemoteConfigDefaults } from "nsh-firebase/remote-config";
import { mountContract, vectorArgs } from "./runner.app";

const PRODUCT = "firebase.remote-config.";
const CALL_TURNS = 100;

const config = getRemoteConfig(initializeApp(demoOptions(), "secondary"));
const of = <T,>(call: string) => vectorArgs<T>(PRODUCT + call);

const configured = of<{ minimumFetchIntervalMs: number; fetchTimeoutMs: number }>("configure");

async function listenOnce(): Promise<void> {
  let failure: unknown = null;
  const off = config.onConfigUpdate({
    next: () => {},
    error: (error) => {
      failure = error;
    },
    complete: () => {},
  });
  for (let turn = 0; turn < CALL_TURNS && failure === null; turn += 1) await Promise.resolve();
  off();
  for (let turn = 0; turn < CALL_TURNS; turn += 1) await Promise.resolve();
  if (failure) throw failure;
}

mountContract([
  { name: PRODUCT + "setDefaults", run: () => config.setDefaults(of<{ map: RemoteConfigDefaults }>("setDefaults").map) },
  { name: PRODUCT + "getDefaults", run: () => config.getDefaults() },
  { name: PRODUCT + "get", run: () => config.get(of<{ key: string }>("get").key) },
  { name: PRODUCT + "fetchAndActivate", run: () => config.fetchAndActivate() },
  {
    name: PRODUCT + "configure",
    run: () =>
      config.setConfigSettings({
        minimumFetchIntervalMillis: configured.minimumFetchIntervalMs,
        fetchTimeoutMillis: configured.fetchTimeoutMs,
      }),
  },
  { name: PRODUCT + "fetch", run: () => config.fetch(of<{ expirationSeconds: number }>("fetch").expirationSeconds) },
  { name: PRODUCT + "activate", run: () => config.activate() },
  { name: PRODUCT + "ensureInitialized", run: () => config.ensureInitialized() },
  { name: PRODUCT + "getAll", run: () => config.getAll() },
  { name: PRODUCT + "info", run: () => config.info() },
  {
    name: PRODUCT + "setCustomSignals",
    run: () => config.setCustomSignals(of<{ signals: CustomSignals }>("setCustomSignals").signals),
  },
  {
    name: PRODUCT + "setDefaultsFromResource",
    run: () => config.setDefaultsFromResource(of<{ name: string }>("setDefaultsFromResource").name),
  },
  { name: PRODUCT + "reset", run: () => config.reset() },
  { name: PRODUCT + "startUpdates", run: listenOnce },
  { name: PRODUCT + "stopUpdates", run: listenOnce, fireAndForget: true },
]);
