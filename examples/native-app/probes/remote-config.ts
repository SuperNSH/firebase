import { type Probe } from "./call";

export const remoteConfig: Probe<"remote-config"> = {
  "firebase.remote-config.setDefaults": { map: { probe: "yes" } },
  "firebase.remote-config.getDefaults": {},
  "firebase.remote-config.get": { key: "probe" },
  "firebase.remote-config.fetchAndActivate": {},
  "firebase.remote-config.configure": { minimumFetchIntervalMs: 0, fetchTimeoutMs: 5000 },
  "firebase.remote-config.fetch": {},
  "firebase.remote-config.activate": {},
  "firebase.remote-config.ensureInitialized": {},
  "firebase.remote-config.getAll": {},
  "firebase.remote-config.info": {},
  "firebase.remote-config.setCustomSignals": { signals: { probe: "yes" } },
  "firebase.remote-config.reset": {},
  "firebase.remote-config.setDefaultsFromResource": { name: "none" },
  "firebase.remote-config.startUpdates": {},
  "firebase.remote-config.stopUpdates": {},
};
