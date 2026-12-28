import { platform } from "nsh";
import { EventBus } from "./bus";
import { CODES, FirebaseError } from "./error";
import { log } from "./log";
import { configureApps, type NativeCapabilities, nativePost, registerAppSource, settledCapabilities } from "./native";
import { createTier, type FirebaseTier } from "./tier";
import {
  connectEmulator,
  type EmulatedService,
  type EmulatorEndpoint,
  type FirebaseOptions,
  type FirebaseService,
  serviceUrl,
  validateOptions,
} from "./options";
import {
  type AppCheckTokenProvider,
  type AppCheckTokenRequest,
  type AuthTokenListener,
  type AuthTokenProvider,
  TokenHub,
} from "./tokens";
import { SDK_VERSION } from "./version";

export interface FirebaseAppConfig {
  name?: string;
  automaticDataCollectionEnabled?: boolean;
}

export interface RequestHeaderOptions {
  auth?: "Bearer" | "Firebase";
  forceRefresh?: boolean;
  limitedUseAppCheck?: boolean;
}

type Disposer = () => void | Promise<void>;

const DEFAULT_NAME = "[DEFAULT]";

export class FirebaseApp {
  readonly name: string;
  readonly options: FirebaseOptions;
  readonly events: EventBus;
  readonly tier: FirebaseTier;
  private readonly tokens = new TokenHub();
  private readonly disposers = new Set<Disposer>();
  private dataCollection: boolean;
  private gone = false;

  constructor(name: string, options: FirebaseOptions, automaticDataCollectionEnabled = true) {
    this.name = name;
    this.options = { ...options, emulator: { ...options.emulator } };
    this.events = new EventBus();
    this.tier = createTier();
    this.dataCollection = automaticDataCollectionEnabled;
  }

  get deleted(): boolean {
    return this.gone;
  }

  get automaticDataCollectionEnabled(): boolean {
    return this.dataCollection;
  }

  set automaticDataCollectionEnabled(enabled: boolean) {
    this.dataCollection = enabled;
    nativePost("firebase.core.setAutomaticDataCollectionEnabled", {
      ...(this.name === DEFAULT_NAME ? {} : { app: this.name }),
      enabled,
    });
  }

  connectEmulator(service: EmulatedService, endpoint: EmulatorEndpoint): void {
    connectEmulator(this.options, service, endpoint);
  }

  serviceUrl(service: FirebaseService, region?: string): string {
    return serviceUrl(this.options, service, region);
  }

  setAuthTokenProvider(provider: AuthTokenProvider | null): void {
    this.assertActive();
    this.tokens.setAuthProvider(provider);
  }

  setAppCheckTokenProvider(provider: AppCheckTokenProvider | null): void {
    this.assertActive();
    this.tokens.setAppCheckProvider(provider);
  }

  async authToken(forceRefresh = false): Promise<string | null> {
    this.assertActive();
    return this.tokens.authToken(forceRefresh);
  }

  async appCheckToken(request: AppCheckTokenRequest = {}): Promise<string | null> {
    this.assertActive();
    return this.tokens.appCheckToken(request);
  }

  onAuthTokenChanged(listener: AuthTokenListener): () => void {
    return this.tokens.onAuthTokenChanged(listener);
  }

  notifyAuthTokenChanged(token: string | null): void {
    this.tokens.authTokenChanged(token);
  }

  announcedAuthToken(): string | null | undefined {
    return this.tokens.announcedToken();
  }

  async requestHeaders(options: RequestHeaderOptions = {}): Promise<Record<string, string>> {
    this.assertActive();
    const headers: Record<string, string> = restrictedKeyHeaders(await settledCapabilities());
    if (platform.os !== "web") headers["X-Goog-Api-Client"] = `gl-nsh/ fire/${SDK_VERSION}`;
    const appCheck = await this.tokens.appCheckToken({ limitedUse: options.limitedUseAppCheck }).catch(() => {
      log("warn", "firebase", "the App Check token provider failed; the request goes without a token");
      return null;
    });
    if (appCheck) headers["X-Firebase-AppCheck"] = appCheck;
    if (options.auth) {
      const token = await this.tokens.authToken(options.forceRefresh === true);
      if (token) headers.Authorization = `${options.auth} ${token}`;
    }
    return headers;
  }

  onDelete(dispose: Disposer): () => void {
    this.disposers.add(dispose);
    return () => {
      this.disposers.delete(dispose);
    };
  }

  assertActive(): void {
    if (this.gone) throw new FirebaseError(CODES.appDeleted, `the app \`${this.name}\` was deleted`);
  }

  async dispose(): Promise<void> {
    if (this.gone) return;
    this.gone = true;
    this.tokens.dispose();
    const disposers = [...this.disposers];
    this.disposers.clear();
    const results = await Promise.allSettled(disposers.map(async (dispose) => dispose()));
    const failed = results.filter((result) => result.status === "rejected").length;
    if (failed > 0) log("warn", "firebase", `${failed} services did not shut down with the app ${this.name}`);
  }
}

function restrictedKeyHeaders(capabilities: NativeCapabilities | null): Record<string, string> {
  if (!capabilities?.applicationId) return {};
  if (capabilities.platform === "android") {
    return {
      "X-Android-Package": capabilities.applicationId,
      ...(capabilities.signingSha1 ? { "X-Android-Cert": capabilities.signingSha1 } : {}),
    };
  }
  if (capabilities.platform === "web") return {};
  return { "X-Ios-Bundle-Identifier": capabilities.applicationId };
}

const apps = new Map<string, { app: FirebaseApp; fingerprint: string }>();

registerAppSource(() => getApps());

function fingerprintOf(options: FirebaseOptions): string {
  return JSON.stringify(options, (_, value: unknown) => {
    if (typeof value !== "object" || value === null || Array.isArray(value)) return value;
    return Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)));
  });
}

export function initializeApp(
  options: FirebaseOptions,
  nameOrConfig: string | FirebaseAppConfig = DEFAULT_NAME,
): FirebaseApp {
  const config = typeof nameOrConfig === "string" ? { name: nameOrConfig } : nameOrConfig;
  const name = config.name ?? DEFAULT_NAME;
  const invalid = validateOptions(options);
  if (invalid) throw invalid;
  const fingerprint = fingerprintOf(options);
  const existing = apps.get(name);
  if (existing) {
    if (existing.fingerprint === fingerprint) return existing.app;
    throw new FirebaseError(CODES.duplicateApp, `the app \`${name}\` already exists with other options`);
  }
  const app = new FirebaseApp(name, options, config.automaticDataCollectionEnabled);
  apps.set(name, { app, fingerprint });
  configureApps();
  return app;
}

export function getApp(name = DEFAULT_NAME): FirebaseApp {
  const entry = apps.get(name);
  if (!entry) {
    throw new FirebaseError(CODES.noApp, `no app named \`${name}\`; call initializeApp first`);
  }
  return entry.app;
}

export function getApps(): FirebaseApp[] {
  return [...apps.values()].map((entry) => entry.app);
}

export async function deleteApp(app: FirebaseApp): Promise<void> {
  if (apps.get(app.name)?.app === app) apps.delete(app.name);
  await app.dispose();
}
