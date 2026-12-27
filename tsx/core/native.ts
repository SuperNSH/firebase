import { host, platform } from "nsh";
import { withDeadline, type CallOptions } from "./deadline";
import { CODES, FirebaseError, toFirebaseError } from "./error";
import { EventHub } from "./events";
import { log } from "./log";
import type { FirebaseOptions } from "./options";
import {
  WIRE_DEFAULT_TIMEOUT_MS,
  WIRE_EVENT_QUEUE_LIMIT,
  WIRE_FEATURES,
  WIRE_PROTOCOL,
  WIRE_REQUIRED,
  WIRE_TIMEOUTS,
  type WireCalls,
  type WireEvents,
} from "./wire.gen";

export interface FirebaseNativeModule {
  available(): boolean;
  capabilities(): string;
  call(name: string, json: string): Promise<string>;
  listen(listener: (event: string, json: string) => void): () => void;
}

export interface NativeFiles {
  readFile(path: string, offset: number, length: number): Promise<Uint8Array>;
  writeFile(path: string, offset: number, bytes: Uint8Array): Promise<void>;
  renameFile(from: string, to: string): Promise<void>;
  removeFile(path: string): Promise<void>;
  removeCopy?(path: string): Promise<void>;
}

export interface NativeCapabilities {
  platform: string;
  products: string[];
  features: string[];
  applicationId?: string;
  signingSha1?: string;
  configured: boolean;
}

export interface ConfigurableApp {
  name: string;
  options: FirebaseOptions;
  automaticDataCollectionEnabled: boolean;
}

type WireName = keyof WireCalls;
type Reply<N extends WireName> = WireCalls[N]["reply"];
type HostProbe = { kind: "none" } | { kind: "legacy" } | { kind: "listed"; capabilities: NativeCapabilities };
type Route =
  | { kind: "pure" }
  | { kind: "legacy" }
  | { kind: "host"; capabilities: NativeCapabilities }
  | { kind: "module"; module: FirebaseNativeModule; capabilities: NativeCapabilities };

const CAPABILITIES = "firebase.core.capabilities";
const CONFIGURE = "firebase.core.configure";
const DATA_COLLECTION = "firebase.core.setAutomaticDataCollectionEnabled";
const DEFAULT_APP = "[DEFAULT]";
const NONE: NativeCapabilities = { platform: "", products: [], features: [], configured: false };

const hub = new EventHub(WIRE_EVENT_QUEUE_LIMIT);
const unhandledByLegacyHost = new Set<string>();

let listApps: () => ConfigurableApp[] = () => [];
let current: { module: FirebaseNativeModule; capabilities: NativeCapabilities; stop: () => void } | null = null;
let hostProbe: Promise<HostProbe> | null = null;
let hostProbed: HostProbe | null = null;
let configurations = new WeakMap<ConfigurableApp, Promise<void>>();

function strings(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item) => typeof item === "string") : [];
}

function readCapabilities(value: unknown): NativeCapabilities | null {
  const raw = value as Record<string, unknown> | null;
  if (typeof raw !== "object" || raw === null || raw.protocol !== WIRE_PROTOCOL) return null;
  return {
    platform: typeof raw.platform === "string" ? raw.platform : "",
    products: strings(raw.products),
    features: strings(raw.features),
    applicationId: typeof raw.applicationId === "string" ? raw.applicationId : undefined,
    signingSha1: typeof raw.signingSha1 === "string" ? raw.signingSha1 : undefined,
    configured: raw.configured === true,
  };
}

function moduleCapabilities(module: FirebaseNativeModule): NativeCapabilities {
  try {
    const capabilities = readCapabilities(JSON.parse(module.capabilities()));
    if (!capabilities) return NONE;
    return module.available() ? capabilities : { ...capabilities, products: [] };
  } catch {
    log("warn", "firebase", "the native module gave no capabilities; it is not used");
    return NONE;
  }
}

function listen(module: FirebaseNativeModule): () => void {
  try {
    return module.listen((event, json) => {
      let payload: unknown;
      try {
        payload = JSON.parse(json);
      } catch {
        log("warn", "firebase", `${event} arrived with a payload that is not JSON`);
        return;
      }
      hub.dispatch(event, payload);
    });
  } catch {
    log("warn", "firebase", "the native module sends no events");
    return () => {};
  }
}

export function useNative(module: FirebaseNativeModule): void {
  try {
    current?.stop();
  } catch {
    log("warn", "firebase", "the replaced native module did not stop its events");
  }
  current = { module, capabilities: moduleCapabilities(module), stop: listen(module) };
  configurations = new WeakMap();
  configureApps();
}

export function nativeFiles(): NativeFiles | null {
  const module = current?.module as (FirebaseNativeModule & Partial<NativeFiles>) | undefined;
  if (platform.os === "web" || !module?.readFile || !module.writeFile || !module.renameFile || !module.removeFile) return null;
  return module as FirebaseNativeModule & NativeFiles;
}

export function registerAppSource(source: () => ConfigurableApp[]): void {
  listApps = source;
}

export function configureApps(): void {
  if (current) void configured({ kind: "module", ...current });
}

async function configure(route: Route, app: ConfigurableApp): Promise<void> {
  await send(route, CONFIGURE, configureArgs(app), WIRE_DEFAULT_TIMEOUT_MS);
  if (!app.automaticDataCollectionEnabled) {
    await send(route, DATA_COLLECTION, { ...appArg(app), enabled: false }, WIRE_DEFAULT_TIMEOUT_MS);
  }
}

function appArg(app: ConfigurableApp): { app?: string } {
  return app.name === DEFAULT_APP ? {} : { app: app.name };
}

function configureArgs(app: ConfigurableApp): WireCalls["firebase.core.configure"]["args"] {
  const { options } = app;
  return {
    ...appArg(app),
    options: {
      apiKey: options.apiKey,
      appId: options.appId,
      projectId: options.projectId,
      messagingSenderId: options.messagingSenderId,
      storageBucket: options.storageBucket,
      databaseURL: options.databaseURL,
      measurementId: options.measurementId,
      clientId: platform.os === "android" ? options.androidClientId : options.iosClientId,
      bundleId: options.iosBundleId,
      appGroupId: options.appGroupId,
    },
  };
}

async function configured(route: Route): Promise<void> {
  if (!needsConfiguring(route)) return;
  await Promise.all(listApps().map((app) => configurationOf(route, app)));
}

function needsConfiguring(route: Route): boolean {
  if (route.kind === "module") return route.capabilities.products.length > 0;
  return route.kind === "host" && !route.capabilities.configured;
}

function configurationOf(route: Route, app: ConfigurableApp): Promise<void> {
  let attempt = configurations.get(app);
  if (!attempt) {
    attempt = withDeadline(CONFIGURE, WIRE_DEFAULT_TIMEOUT_MS, undefined, () =>
      configure(route, app),
    ).catch((error) =>
      log("error", "firebase", `native Firebase was not configured: ${toFirebaseError(error).code}`),
    );
    configurations.set(app, attempt);
  }
  return attempt;
}

export function probeHost(): Promise<HostProbe> {
  hostProbe ??= readHost().then((probe) => {
    hostProbed = probe;
    return probe;
  });
  return hostProbe;
}

async function readHost(): Promise<HostProbe> {
  if (!host.available()) return { kind: "none" };
  try {
    const reply = await host.call(CAPABILITIES, {}, { timeout: WIRE_TIMEOUTS[CAPABILITIES] });
    const capabilities = readCapabilities(reply);
    return capabilities ? { kind: "listed", capabilities } : { kind: "legacy" };
  } catch (error) {
    if (platform.os === "web" || toFirebaseError(error).code === CODES.timeout) return { kind: "none" };
    return { kind: "legacy" };
  }
}

function lists(capabilities: NativeCapabilities, name: string): boolean {
  const feature = WIRE_FEATURES[name as WireName];
  if (feature) return capabilities.features.includes(feature);
  const product = name.split(".")[1];
  return product === "core" ? capabilities.products.length > 0 : capabilities.products.includes(product);
}

async function routeOf(name: string): Promise<Route> {
  if (current && lists(current.capabilities, name)) return { kind: "module", ...current };
  const probe = await probeHost();
  if (probe.kind === "legacy") return { kind: "legacy" };
  if (probe.kind === "listed" && lists(probe.capabilities, name)) {
    return { kind: "host", capabilities: probe.capabilities };
  }
  return { kind: "pure" };
}

function unavailable(name: string): FirebaseError {
  return new FirebaseError(
    CODES.unavailable,
    `no native module or host answers \`${name}\``,
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

async function send(route: Route, name: WireName, args: unknown, timeoutMs: number): Promise<unknown> {
  switch (route.kind) {
    case "pure":
      throw unavailable(name);
    case "module":
      return JSON.parse(await route.module.call(name, JSON.stringify(args)));
    case "host":
    case "legacy":
      return await host.call(name, args, { timeout: timeoutMs });
  }
}

function checked(route: Route, name: WireName, reply: unknown): unknown {
  if (route.kind === "legacy") return reply;
  const object = reply ?? {};
  if (typeof object !== "object") throw new FirebaseError(CODES.hostError, `${name} did not answer an object`);
  const missing = (WIRE_REQUIRED[name] ?? []).filter((field) => !(field in object));
  if (missing.length > 0) {
    throw new FirebaseError(CODES.hostError, `${name} answered without ${missing.join(", ")}`);
  }
  return object;
}

async function perform(route: Route, name: WireName, args: unknown, timeoutMs: number): Promise<unknown> {
  await configured(route);
  return checked(route, name, await send(route, name, args, timeoutMs));
}

const timeoutOf = (name: WireName, options: CallOptions) =>
  options.timeoutMs ?? WIRE_TIMEOUTS[name] ?? WIRE_DEFAULT_TIMEOUT_MS;

export async function nativeCall<N extends WireName>(
  name: N,
  args: WireCalls[N]["args"],
  options: CallOptions = {},
): Promise<Reply<N>> {
  const timeoutMs = timeoutOf(name, options);
  try {
    const reply = await withDeadline(name, timeoutMs, options.signal, async () =>
      perform(await routeOf(name), name, args, timeoutMs),
    );
    return reply as Reply<N>;
  } catch (error) {
    throw toFirebaseError(error);
  }
}

export async function nativeCallOr<N extends WireName, T>(
  name: N,
  args: WireCalls[N]["args"],
  pure: () => Promise<T>,
  options: CallOptions = {},
): Promise<Reply<N> | T> {
  const route = await routeOf(name);
  if (route.kind === "pure" || (route.kind === "legacy" && unhandledByLegacyHost.has(name))) return pure();
  try {
    return await nativeCall(name, args, options);
  } catch (error) {
    if (route.kind === "legacy" && refusedByLegacyHost(error as FirebaseError)) {
      unhandledByLegacyHost.add(name);
      return pure();
    }
    throw error;
  }
}

function refusedByLegacyHost(error: FirebaseError): boolean {
  return (
    error.code === CODES.accessDenied ||
    (error.code === CODES.hostError && error.message.includes("handles no "))
  );
}

export function nativePost<N extends WireName>(name: N, args: WireCalls[N]["args"]): void {
  nativeCall(name, args).catch((error: FirebaseError) => {
    if (error.code !== CODES.unavailable) log("warn", "firebase", `${name} failed: ${error.code}`);
  });
}

export function nativeOn<E extends keyof WireEvents>(event: E, listener: (payload: WireEvents[E]) => void): () => void {
  const typed = listener as (payload: unknown) => void;
  const offModule = hub.on(event, typed);
  const offHost = host.on(event, typed);
  return () => {
    offModule();
    offHost();
  };
}

export async function isNativeSupported(name: WireName): Promise<boolean> {
  return (await routeOf(name)).kind !== "pure";
}

export async function settledCapabilities(): Promise<NativeCapabilities | null> {
  if (!knownCapabilities() && platform.os !== "web") await probeHost();
  return knownCapabilities();
}

export function knownCapabilities(): NativeCapabilities | null {
  if (current && current.capabilities !== NONE) return current.capabilities;
  if (hostProbed?.kind === "listed") return hostProbed.capabilities;
  return null;
}
