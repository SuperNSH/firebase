import { platform } from "nsh";
import { CODES, FirebaseError } from "./error";

export interface EmulatorEndpoint {
  host?: string;
  port: number;
}

export interface EmulatorOptions {
  auth?: EmulatorEndpoint;
  database?: EmulatorEndpoint;
  storage?: EmulatorEndpoint;
  firestore?: EmulatorEndpoint;
  functions?: EmulatorEndpoint;
  dataConnect?: EmulatorEndpoint;
  keepLoopback?: boolean;
}

export type EmulatedService = Exclude<keyof EmulatorOptions, "keepLoopback">;

export type FirebaseService =
  | "identityToolkit"
  | "secureToken"
  | "database"
  | "firestore"
  | "functions"
  | "storage"
  | "dataConnect"
  | "installations"
  | "remoteConfig"
  | "remoteConfigRealtime"
  | "appCheck"
  | "ai";

export interface FirebaseOptions {
  apiKey: string;
  appId: string;
  projectId: string;
  databaseURL?: string;
  authURL?: string;
  storageBucket?: string;
  authDomain?: string;
  messagingSenderId?: string;
  measurementId?: string;
  iosClientId?: string;
  androidClientId?: string;
  iosBundleId?: string;
  appGroupId?: string;
  deepLinkURLScheme?: string;
  trackingId?: string;
  recaptchaSiteKey?: string;
  emulator?: EmulatorOptions;
}

export function demoOptions(): FirebaseOptions {
  return {
    apiKey: "demo-nsh-fake-api-key",
    appId: "1:000000000000:web:demo-nsh",
    projectId: "demo-nsh",
    databaseURL: "http://127.0.0.1:19000",
    authURL: "http://127.0.0.1:19099",
    storageBucket: "demo-nsh.firebasestorage.app",
    emulator: {
      auth: { host: "127.0.0.1", port: 19099 },
      database: { host: "127.0.0.1", port: 19000 },
      storage: { host: "127.0.0.1", port: 19199 },
    },
  };
}

const DEFAULT_EMULATOR_HOST = "127.0.0.1";

const LOOPBACK = ["localhost", DEFAULT_EMULATOR_HOST];

const ANDROID_EMULATOR_HOST = "10.0.2.2";

export function connectEmulator(options: FirebaseOptions, service: EmulatedService, endpoint: EmulatorEndpoint): void {
  const emulator = (options.emulator ??= {});
  const isLoopback = LOOPBACK.includes(endpoint.host ?? DEFAULT_EMULATOR_HOST);
  const remap = platform.os === "android" && isLoopback && !emulator.keepLoopback;
  emulator[service] = remap ? { ...endpoint, host: ANDROID_EMULATOR_HOST } : endpoint;
}

function emulatorUrl(options: FirebaseOptions, service: EmulatedService): string | null {
  const endpoint = options.emulator?.[service];
  return endpoint ? `http://${endpoint.host ?? DEFAULT_EMULATOR_HOST}:${endpoint.port}` : null;
}

export function authBaseUrl(options: FirebaseOptions): string | null {
  return emulatorUrl(options, "auth") ?? options.authURL ?? null;
}

export function databaseBaseUrl(options: FirebaseOptions): string | null {
  return (
    emulatorUrl(options, "database") ??
    options.databaseURL ??
    `https://${options.projectId}-default-rtdb.firebaseio.com`
  );
}

export function storageBaseUrl(options: FirebaseOptions): string | null {
  const emulated = emulatorUrl(options, "storage");
  if (emulated) return emulated;
  const bucket = options.storageBucket;
  return bucket ? `https://firebasestorage.googleapis.com/v0/b/${bucket}/o` : null;
}

function authServiceUrl(options: FirebaseOptions, host: string): string {
  const base = authBaseUrl(options);
  return base ? `${base.replace(/\/+$/, "")}/${host}` : `https://${host}`;
}

export function serviceUrl(options: FirebaseOptions, service: FirebaseService, region = "us-central1"): string {
  switch (service) {
    case "identityToolkit":
      return authServiceUrl(options, "identitytoolkit.googleapis.com");
    case "secureToken":
      return authServiceUrl(options, "securetoken.googleapis.com");
    case "database":
      return databaseBaseUrl(options) as string;
    case "firestore":
      return emulatorUrl(options, "firestore") ?? "https://firestore.googleapis.com";
    case "storage":
      return emulatorUrl(options, "storage") ?? "https://firebasestorage.googleapis.com";
    case "dataConnect":
      return emulatorUrl(options, "dataConnect") ?? "https://firebasedataconnect.googleapis.com";
    case "functions": {
      const emulated = emulatorUrl(options, "functions");
      return emulated
        ? `${emulated}/${options.projectId}/${region}`
        : `https://${region}-${options.projectId}.cloudfunctions.net`;
    }
    case "installations":
      return "https://firebaseinstallations.googleapis.com";
    case "remoteConfig":
      return "https://firebaseremoteconfig.googleapis.com";
    case "remoteConfigRealtime":
      return "https://firebaseremoteconfigrealtime.googleapis.com";
    case "appCheck":
      return "https://firebaseappcheck.googleapis.com";
    case "ai":
      return "https://firebasevertexai.googleapis.com";
  }
}

export function validateOptions(options: FirebaseOptions): FirebaseError | null {
  if (!options.projectId) {
    return new FirebaseError(CODES.invalidArgument, "FirebaseOptions.projectId is empty");
  }
  return null;
}

export function optionsFromConfig(config: unknown): FirebaseOptions {
  const object = shape(config, "the config is not a JSON object");
  const string = (key: string): string | undefined => {
    const value = object[key];
    if (value === undefined || value === null) return undefined;
    if (typeof value !== "string") {
      throw new FirebaseError(CODES.invalidArgument, `${key} is not a string`);
    }
    return value;
  };
  let emulator: Record<string, unknown> | null = null;
  if (object.emulator !== undefined && object.emulator !== null) {
    emulator = shape(object.emulator, "emulator is not an object");
  }
  const endpoint = (product: string): EmulatorEndpoint | undefined => {
    const value = emulator?.[product];
    if (value === undefined || value === null) return undefined;
    const endpoint = shape(value, `emulator.${product} is not an object`);
    const port = endpoint.port;
    if (typeof port !== "number" || !Number.isInteger(port) || port < 0) {
      throw new FirebaseError(
        CODES.invalidArgument,
        `emulator.${product}.port is not a number`,
      );
    }
    if (port > 65535) {
      throw new FirebaseError(
        CODES.invalidArgument,
        `emulator.${product}.port is out of range`,
      );
    }
    const host = endpoint.host === null ? undefined : endpoint.host;
    if (host !== undefined && typeof host !== "string") {
      throw new FirebaseError(CODES.invalidArgument, `emulator.${product}.host is not a string`);
    }
    return { host, port };
  };
  const options: FirebaseOptions = {
    apiKey: string("apiKey") ?? "",
    appId: string("appId") ?? "",
    projectId: string("projectId") ?? "",
    databaseURL: string("databaseURL") ?? string("databaseUrl"),
    authURL: string("authURL") ?? string("authUrl"),
    storageBucket: string("storageBucket"),
    authDomain: string("authDomain"),
    messagingSenderId: string("messagingSenderId"),
    measurementId: string("measurementId"),
    iosClientId: string("iosClientId"),
    androidClientId: string("androidClientId"),
    iosBundleId: string("iosBundleId"),
    appGroupId: string("appGroupId"),
    deepLinkURLScheme: string("deepLinkURLScheme"),
    trackingId: string("trackingId"),
    recaptchaSiteKey: string("recaptchaSiteKey"),
    emulator: {
      auth: endpoint("auth"),
      database: endpoint("database"),
      storage: endpoint("storage"),
      firestore: endpoint("firestore"),
      functions: endpoint("functions"),
      dataConnect: endpoint("dataConnect"),
      keepLoopback: emulator?.keepLoopback === true,
    },
  };
  const invalid = validateOptions(options);
  if (invalid) throw invalid;
  return options;
}

function shape(value: unknown, message: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FirebaseError(CODES.invalidArgument, message);
  }
  return value as Record<string, unknown>;
}
