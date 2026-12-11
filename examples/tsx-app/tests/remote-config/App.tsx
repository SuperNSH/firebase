import { host, mount, signal, Text, View } from "nsh";
import { deleteApp, demoOptions, FirebaseError, initializeApp, toFirebaseError } from "nsh-firebase/core";
import type { KeyValueStore } from "nsh-firebase/installations";
import {
  activate,
  ensureInitialized,
  fetchAndActivate,
  fetchConfig,
  getAll,
  getBoolean,
  getNumber,
  getRemoteConfig,
  getString,
  getValue,
  isSupported,
  onConfigUpdate,
  RemoteConfig,
  reset,
  SDK_VERSION,
  setCustomSignals,
  setDefaultsFromResource,
  setLogLevel,
} from "nsh-firebase/remote-config";
import type { CustomSignals } from "nsh-firebase/remote-config";

const rejectingStore: KeyValueStore = {
  get: () => Promise.reject(new Error("the store is closed")),
  set: () => Promise.reject(new Error("the store is closed")),
  remove: () => Promise.reject(new Error("the store is closed")),
};

const firebase = initializeApp(demoOptions(), String(host.params.app ?? "[DEFAULT]"));

const INITIAL = { status: 200, eTag: "etag-0", config: { greeting: "from the server" }, templateVersion: 1 };

function makeClient() {
  switch (host.params.client) {
    case "template":
      return getRemoteConfig(firebase, { templateId: "other" });
    case "initial":
      return getRemoteConfig(firebase, { initialFetchResponse: INITIAL });
    case "rejecting":
      return new RemoteConfig(null, { app: firebase, store: rejectingStore });
    default:
      return getRemoteConfig(firebase);
  }
}

const config = makeClient();
const line = signal("ready");
const updates = signal("updates:");
let stopUpdates = () => {};

const values = () =>
  Object.entries(getAll(config))
    .map(([key, value]) => `${key}=${value.asString()}/${value.getSource()}`)
    .join(" ");

const codeOf = (work: Promise<unknown> | (() => unknown)) =>
  Promise.resolve(typeof work === "function" ? Promise.resolve().then(work) : work).then(
    (value) => `ok ${value}`,
    (error) => toFirebaseError(error).code,
  );

const ACTIONS: Record<string, () => unknown> = {
  fetch: () => fetchConfig(config),
  "fetch-now": () => config.fetch(0),
  "fetch-activate": () => fetchAndActivate(config),
  activate: () => activate(config),
  values,
  status: async () => `${config.lastFetchStatus} ${JSON.stringify(await config.info())} ${config.fetchTimeMillis}`,
  ready: () => ensureInitialized(config),
  reset: async () => {
    await reset(config);
    return `${values()}|${config.lastFetchStatus}`;
  },
  signals: () => setCustomSignals(config, { tier: "gold", level: 2, dropped: null }),
  "bad-signals": async () => {
    const refuse = (signals: unknown) => codeOf(() => setCustomSignals(config, signals as CustomSignals));
    const many = Object.fromEntries(Array.from({ length: 101 }, (_, index) => [`k${index}`, "v"]));
    return [
      await refuse({ k: true }),
      await refuse({ ["k".repeat(251)]: "v" }),
      await refuse({ k: "v".repeat(501) }),
      await refuse(many),
    ].join(" ");
  },
  settings: async () => {
    config.settings = { minimumFetchIntervalMillis: 1000, fetchTimeoutMillis: 2000 };
    const refused = await codeOf(config.setConfigSettings({ fetchTimeoutMillis: -1 }));
    return `${JSON.stringify(config.settings)} ${refused}`;
  },
  defaults: async () => {
    await config.setDefaults({ greeting: "default", count: 3, on: true });
    return [
      getString(config, "greeting"),
      getNumber(config, "count"),
      getBoolean(config, "on"),
      getValue(config, "toString").getSource(),
    ].join(" ");
  },
  resource: () => setDefaultsFromResource(config, "remote_config_defaults"),
  supported: async () => `${await isSupported()} ${typeof SDK_VERSION}`,
  again: () => {
    setLogLevel(config, "silent");
    const other = { ...INITIAL, eTag: "etag-9" };
    const same = getRemoteConfig(firebase) === getRemoteConfig(firebase);
    return codeOf(() => getRemoteConfig(firebase, { initialFetchResponse: other })).then((code) => `${same} ${code}`);
  },
  listen: () => {
    const offThrowing = onConfigUpdate(config, {
      next: () => {
        throw new Error("an observer threw");
      },
      error: () => {},
      complete: () => {},
    });
    const off = onConfigUpdate(config, {
      next: (update) => updates.set(`${updates()} [${[...update.getUpdatedKeys()].sort()}]`),
      error: (error) => updates.set(`${updates()} ${error instanceof FirebaseError ? error.code : "uncoded"}`),
      complete: () => {},
    });
    stopUpdates = () => {
      offThrowing();
      off();
    };
  },
  unlisten: () => stopUpdates(),
  "delete-app": () => deleteApp(firebase),
};

let count = 0;

function run(name: string): void {
  const turn = (count += 1);
  Promise.resolve()
    .then(ACTIONS[name])
    .then(
      (value) => line.set(`${turn} ${value === undefined ? "done" : value}`),
      (error) => line.set(`${turn} ${toFirebaseError(error).code}`),
    );
}

mount(() => (
  <View class="flex-1 bg-background">
    <Text testID="line">{line()}</Text>
    <Text testID="updates">{updates()}</Text>
    {Object.keys(ACTIONS).map((name) => (
      <View testID={name} role="button" onPress={() => run(name)}>
        <Text>{`run ${name}`}</Text>
      </View>
    ))}
  </View>
));
