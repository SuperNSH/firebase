import type { Crashlytics, CustomKeyValue } from "./crashlytics";
import type { RecordErrorOptions } from "./report";

export function log(crashlytics: Crashlytics, message: string): Promise<void> {
  return crashlytics.log(message);
}

export function setUserId(crashlytics: Crashlytics, id: string): Promise<void> {
  return crashlytics.setUserId(id);
}

export function setAttribute(crashlytics: Crashlytics, key: string, value: CustomKeyValue): Promise<void> {
  return crashlytics.setAttribute(key, value);
}

export function setAttributes(crashlytics: Crashlytics, attributes: Record<string, CustomKeyValue>): Promise<void> {
  return crashlytics.setAttributes(attributes);
}

export function recordError(
  crashlytics: Crashlytics,
  error: unknown,
  nameOrOptions?: string | RecordErrorOptions,
): Promise<void> {
  return crashlytics.recordError(error, nameOrOptions);
}

export function crash(crashlytics: Crashlytics): Promise<void> {
  return crashlytics.crash();
}

export function checkForUnsentReports(crashlytics: Crashlytics): Promise<boolean> {
  return crashlytics.checkForUnsentReports();
}

export function deleteUnsentReports(crashlytics: Crashlytics): Promise<void> {
  return crashlytics.deleteUnsentReports();
}

export function sendUnsentReports(crashlytics: Crashlytics): Promise<void> {
  return crashlytics.sendUnsentReports();
}

export function didCrashOnPreviousExecution(crashlytics: Crashlytics): Promise<boolean> {
  return crashlytics.didCrashOnPreviousExecution();
}

export function setCrashlyticsCollectionEnabled(crashlytics: Crashlytics, enabled: boolean): Promise<void> {
  return crashlytics.setCrashlyticsCollectionEnabled(enabled);
}

export function isCrashlyticsCollectionEnabled(crashlytics: Crashlytics): Promise<boolean> {
  return crashlytics.isCrashlyticsCollectionEnabled();
}
