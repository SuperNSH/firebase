import { CODES, FirebaseError, getApp, isNativeSupported, log, nativeCallOr, nativeOn, toFirebaseError } from "../core";
import type { FirebaseApp, WireCalls, WireEvents } from "../core";
import { NATIVE_GET_DEFAULTS, NativeRemoteConfig, type NativeCaller, type NativeName } from "./native";
import { RemoteConfig } from "./pure";
import { DEFAULT_NAMESPACE } from "./rest";
import type {
  ConfigUpdateObserver,
  CustomSignals,
  FetchAndActivateResult,
  FetchResponse,
  RemoteConfigClient,
  RemoteConfigConfig,
  RemoteConfigDefaults,
  RemoteConfigInfo,
  RemoteConfigLogLevel,
  RemoteConfigSettings,
  RemoteConfigStatus,
  Unsubscribe,
} from "./types";
import type { RemoteConfigValue } from "./value";

class NotNative extends FirebaseError {
  constructor(name: string) {
    super(CODES.unavailable, `nothing native answers ${name}`);
  }
}

function nativeAnswer(name: NativeName, args: Record<string, unknown>): Promise<unknown> {
  return nativeCallOr(name, args as WireCalls[NativeName]["args"], () => Promise.reject(new NotNative(name)));
}

class TieredRemoteConfig implements RemoteConfigClient {
  readonly pure: RemoteConfig;
  private readonly native: NativeRemoteConfig;
  private usesNative = false;

  constructor(
    readonly app: FirebaseApp,
    readonly initialFetchResponse: FetchResponse | undefined,
    templateId: string,
  ) {
    this.pure = new RemoteConfig(null, { app, templateId, initialFetchResponse });
    this.native = new NativeRemoteConfig(this.caller(), app);
  }

  get lastFetchStatus(): RemoteConfigStatus {
    return this.used().lastFetchStatus;
  }

  get fetchTimeMillis(): number {
    return this.used().fetchTimeMillis;
  }

  get settings(): RemoteConfigSettings {
    return this.pure.settings;
  }

  set settings(settings: RemoteConfigSettings) {
    this.pure.settings = settings;
    this.setConfigSettings(settings).catch((error) => report("settings", error));
  }

  get defaultConfig(): RemoteConfigDefaults {
    return this.pure.defaultConfig;
  }

  set defaultConfig(defaults: RemoteConfigDefaults) {
    this.pure.defaultConfig = defaults;
    this.setDefaults(defaults).catch((error) => report("defaultConfig", error));
  }

  async setConfigSettings(settings: Partial<RemoteConfigSettings>): Promise<void> {
    await this.pure.setConfigSettings(settings);
    await this.attempt((client) => client.setConfigSettings(settings));
  }

  async setDefaults(defaults: RemoteConfigDefaults): Promise<void> {
    await this.pure.setDefaults(defaults);
    await this.attempt((client) => client.setDefaults(defaults));
  }

  getDefaults(): Promise<RemoteConfigDefaults> {
    return this.attempt((client) => client.getDefaults());
  }

  setDefaultsFromResource(resourceName: string): Promise<void> {
    return this.attempt((client) => client.setDefaultsFromResource(resourceName));
  }

  ensureInitialized(): Promise<void> {
    return this.attempt((client) => client.ensureInitialized());
  }

  info(): Promise<RemoteConfigInfo> {
    return this.attempt((client) => client.info());
  }

  fetch(expirationSeconds?: number): Promise<void> {
    return this.attempt((client) => client.fetch(expirationSeconds));
  }

  activate(): Promise<boolean> {
    return this.attempt((client) => client.activate());
  }

  fetchAndActivate(): Promise<FetchAndActivateResult> {
    return this.attempt((client) => client.fetchAndActivate());
  }

  setCustomSignals(signals: CustomSignals): Promise<void> {
    return this.attempt((client) => client.setCustomSignals(signals));
  }

  async reset(): Promise<void> {
    await this.attempt((client) => client.reset());
    if (this.usesNative) await this.pure.reset();
  }

  getAll(): Promise<Record<string, RemoteConfigValue>> {
    return this.attempt((client) => client.getAll());
  }

  getValue(key: string): Promise<RemoteConfigValue> {
    return this.attempt((client) => client.getValue(key));
  }

  get(key: string): Promise<string | null> {
    return this.attempt((client) => client.get(key));
  }

  getString(key: string): Promise<string> {
    return this.attempt((client) => client.getString(key));
  }

  getBoolean(key: string): Promise<boolean> {
    return this.attempt((client) => client.getBoolean(key));
  }

  getNumber(key: string): Promise<number> {
    return this.attempt((client) => client.getNumber(key));
  }

  current(key: string): RemoteConfigValue {
    return this.used().current(key);
  }

  currentAll(): Record<string, RemoteConfigValue> {
    return this.used().currentAll();
  }

  onConfigUpdate(observer: ConfigUpdateObserver): Unsubscribe {
    let stopped = false;
    let off: Unsubscribe = () => {};
    const usePure = async () => {
      const refused = await this.hostOwnsTheConfig();
      if (stopped) return;
      if (refused) observer.error(unavailable());
      else off = this.pure.onConfigUpdate(observer);
    };
    off = this.native.onConfigUpdate({
      next: (update) => observer.next(update),
      error: (error) => {
        if (error instanceof NotNative) void usePure();
        else observer.error(error);
      },
      complete: () => observer.complete(),
    });
    return () => {
      stopped = true;
      off();
    };
  }

  setLogLevel(level: RemoteConfigLogLevel): void {
    this.pure.setLogLevel(level);
  }

  private caller(): NativeCaller {
    return {
      call: async (name, args) => {
        try {
          const reply = await nativeAnswer(name, args);
          this.usesNative = true;
          return reply;
        } catch (error) {
          if (!(error instanceof NotNative)) this.usesNative = true;
          throw error;
        }
      },
      on: (event, listener) => nativeOn(event as keyof WireEvents, listener),
    };
  }

  private used(): RemoteConfigClient {
    return this.usesNative ? this.native : this.pure;
  }

  private async attempt<T>(run: (client: RemoteConfigClient) => Promise<T>): Promise<T> {
    try {
      return await run(this.native);
    } catch (error) {
      if (!(error instanceof NotNative)) throw error;
    }
    if (await this.hostOwnsTheConfig()) throw unavailable();
    this.usesNative = false;
    return run(this.pure);
  }

  private async hostOwnsTheConfig(): Promise<boolean> {
    if (!(await isNativeSupported(NATIVE_GET_DEFAULTS))) return false;
    return nativeAnswer(NATIVE_GET_DEFAULTS, {}).then(
      () => true,
      (error) => !(error instanceof NotNative),
    );
  }
}

function unavailable(): FirebaseError {
  return new FirebaseError(CODES.unavailable, "this host's Remote Config does not answer that call");
}

function report(what: string, error: unknown): void {
  log("warn", "remote-config", `${what} was not applied: ${toFirebaseError(error).code}`);
}

const clients = new WeakMap<FirebaseApp, Map<string, TieredRemoteConfig>>();

export function getRemoteConfig(
  app: FirebaseApp = getApp(),
  config: RemoteConfigConfig = {},
): RemoteConfigClient {
  if (config.transport) return new RemoteConfig(config.transport);
  const namespace = config.templateId ?? DEFAULT_NAMESPACE;
  const byNamespace = clients.get(app) ?? new Map<string, TieredRemoteConfig>();
  clients.set(app, byNamespace);
  let client = byNamespace.get(namespace);
  if (!client) {
    client = new TieredRemoteConfig(app, config.initialFetchResponse, namespace);
    byNamespace.set(namespace, client);
  } else if (
    config.initialFetchResponse &&
    JSON.stringify(config.initialFetchResponse) !== JSON.stringify(client.initialFetchResponse)
  ) {
    throw new FirebaseError(CODES.invalidArgument, "Remote Config already started with another initialFetchResponse");
  }
  const isPure = config.forcePure === true || config.templateId !== undefined || config.initialFetchResponse !== undefined;
  return isPure ? client.pure : client;
}
