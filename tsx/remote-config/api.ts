import type {
  ConfigUpdateObserver,
  CustomSignals,
  RemoteConfigClient,
  RemoteConfigLogLevel,
  Unsubscribe,
} from "./types";
import type { RemoteConfigValue } from "./value";

export function activate(remoteConfig: RemoteConfigClient): Promise<boolean> {
  return remoteConfig.activate();
}

export function ensureInitialized(remoteConfig: RemoteConfigClient): Promise<void> {
  return remoteConfig.ensureInitialized();
}

export async function fetchAndActivate(remoteConfig: RemoteConfigClient): Promise<boolean> {
  return (await remoteConfig.fetchAndActivate()).activated;
}

export function fetchConfig(remoteConfig: RemoteConfigClient): Promise<void> {
  return remoteConfig.fetch();
}

export function getAll(remoteConfig: RemoteConfigClient): Record<string, RemoteConfigValue> {
  return remoteConfig.currentAll();
}

export function getValue(remoteConfig: RemoteConfigClient, key: string): RemoteConfigValue {
  return remoteConfig.current(key);
}

export function getString(remoteConfig: RemoteConfigClient, key: string): string {
  return remoteConfig.current(key).asString();
}

export function getBoolean(remoteConfig: RemoteConfigClient, key: string): boolean {
  return remoteConfig.current(key).asBoolean();
}

export function getNumber(remoteConfig: RemoteConfigClient, key: string): number {
  return remoteConfig.current(key).asNumber();
}

export function isSupported(): Promise<boolean> {
  return Promise.resolve(true);
}

export function onConfigUpdate(remoteConfig: RemoteConfigClient, observer: ConfigUpdateObserver): Unsubscribe {
  return remoteConfig.onConfigUpdate(observer);
}

export function reset(remoteConfig: RemoteConfigClient): Promise<void> {
  return remoteConfig.reset();
}

export function setCustomSignals(remoteConfig: RemoteConfigClient, customSignals: CustomSignals): Promise<void> {
  return remoteConfig.setCustomSignals(customSignals);
}

export function setDefaultsFromResource(remoteConfig: RemoteConfigClient, resourceName: string): Promise<void> {
  return remoteConfig.setDefaultsFromResource(resourceName);
}

export function setLogLevel(remoteConfig: RemoteConfigClient, level: RemoteConfigLogLevel): void {
  remoteConfig.setLogLevel(level);
}
