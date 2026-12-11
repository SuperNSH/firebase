import { CODES, FirebaseError, getApp, isNativeSupported, nativeCall } from "../core";
import type { WireCalls } from "../core/wire.gen";
import { type RecordErrorInput, type RecordErrorOptions, reportOf } from "./report";

export type CustomKeyValue = string | number | boolean;

export const UNAVAILABLE = CODES.unavailable;

export const NEEDS_NATIVE_TIER =
  "Firebase Crashlytics needs the native tier: iOS/Android host with firebase.crashlytics.* handlers (Crashlytics has no REST — no honest pure tier exists)";

const DID_CRASH = "firebase.crashlytics.didCrashDuringPreviousExecution";

function unavailable(): FirebaseError {
  return new FirebaseError(UNAVAILABLE, NEEDS_NATIVE_TIER, "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM");
}

function invalidArgument(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

function isCustomValue(value: unknown): value is CustomKeyValue {
  return typeof value === "string" || typeof value === "number" || typeof value === "boolean";
}

function isUnhandled(error: FirebaseError): boolean {
  return (
    error.code === CODES.unavailable ||
    (error.code === CODES.hostError && error.message.includes("handles no "))
  );
}

async function call<N extends keyof WireCalls>(name: N, args: WireCalls[N]["args"]): Promise<WireCalls[N]["reply"]> {
  try {
    return await nativeCall(name, args);
  } catch (error) {
    throw isUnhandled(error as FirebaseError) ? unavailable() : error;
  }
}

function flagOf(name: string, flag: string, value: unknown): boolean {
  if (typeof value === "boolean") return value;
  throw new FirebaseError(CODES.hostError, `\`${name}\` answered without ${flag}`);
}

export class Crashlytics {
  async log(message: string): Promise<void> {
    await call("firebase.crashlytics.log", { message: `${message}` });
  }

  async setUserId(id: string): Promise<void> {
    if (typeof id !== "string") {
      throw invalidArgument("crashlytics.setUserId needs a string id");
    }
    await call("firebase.crashlytics.setUserId", { id });
  }

  async setAttribute(key: string, value: CustomKeyValue): Promise<void> {
    if (!isCustomValue(value)) {
      throw invalidArgument("crashlytics custom keys take a string, number or boolean");
    }
    await call("firebase.crashlytics.setCustomKey", { key, value });
  }

  async setAttributes(attributes: Record<string, CustomKeyValue>): Promise<void> {
    for (const [key, value] of Object.entries(attributes)) {
      await this.setAttribute(key, value);
    }
  }

  async recordError(
    error: RecordErrorInput | Error | unknown,
    nameOrOptions: string | RecordErrorOptions = {},
  ): Promise<void> {
    const options = typeof nameOrOptions === "string" ? { name: nameOrOptions } : nameOrOptions;
    await call("firebase.crashlytics.recordError", reportOf(error, options));
  }

  captureErrors<A extends unknown[], R>(work: (...args: A) => R): (...args: A) => R {
    const record = (error: unknown) => {
      this.recordError(error).catch(() => {});
    };
    return (...args) => {
      let result: R;
      try {
        result = work(...args);
      } catch (error) {
        record(error);
        throw error;
      }
      if (!(result instanceof Promise)) return result;
      return result.catch((error: unknown) => {
        record(error);
        throw error;
      }) as R;
    };
  }

  async crash(): Promise<void> {
    await call("firebase.crashlytics.crash", {});
  }

  async setCrashlyticsCollectionEnabled(enabled: boolean): Promise<void> {
    await call("firebase.crashlytics.setCollectionEnabled", { enabled });
  }

  async isCrashlyticsCollectionEnabled(): Promise<boolean> {
    const name = "firebase.crashlytics.isCollectionEnabled";
    const reply = await call(name, {});
    return flagOf(name, "an enabled flag", reply?.enabled);
  }

  async checkForUnsentReports(): Promise<boolean> {
    const name = "firebase.crashlytics.checkForUnsentReports";
    const reply = await call(name, {});
    return flagOf(name, "an unsent flag", reply?.unsent);
  }

  async deleteUnsentReports(): Promise<void> {
    await call("firebase.crashlytics.deleteUnsentReports", {});
  }

  async sendUnsentReports(): Promise<void> {
    await call("firebase.crashlytics.sendUnsentReports", {});
  }

  async didCrashOnPreviousExecution(): Promise<boolean> {
    const reply = await call(DID_CRASH, {});
    return flagOf(DID_CRASH, "a crashed flag", reply?.crashed);
  }
}

const shared = new Crashlytics();

export function getCrashlytics(): Crashlytics {
  getApp();
  return shared;
}

export function isSupported(): Promise<boolean> {
  return isNativeSupported("firebase.crashlytics.log");
}
