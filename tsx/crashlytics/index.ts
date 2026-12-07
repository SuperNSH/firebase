import { CODES, FirebaseError, getApp, toFirebaseError } from "../core";
import type { FirebaseTier } from "../core";

export type CustomKeyValue = string | number | boolean;

export interface RecordErrorInput {
  code: number;
  message: string;
  stack?: string;
}

export const UNAVAILABLE = "crashlytics/unavailable";

export const NEEDS_NATIVE_TIER =
  "Firebase Crashlytics needs the native tier: iOS/Android host with firebase.crashlytics.* handlers (Crashlytics has no REST — no honest pure tier exists)";

const WIRE = {
  log: "firebase.crashlytics.log",
  setUserId: "firebase.crashlytics.setUserId",
  setCustomKey: "firebase.crashlytics.setCustomKey",
  recordError: "firebase.crashlytics.recordError",
  sendUnsentReports: "firebase.crashlytics.sendUnsentReports",
  didCrash: "firebase.crashlytics.didCrashDuringPreviousExecution",
} as const;

function unavailable(): FirebaseError {
  return new FirebaseError(UNAVAILABLE, NEEDS_NATIVE_TIER, "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM");
}

function invalidArgument(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

function isCustomValue(value: unknown): value is CustomKeyValue {
  return typeof value === "string" || typeof value === "number" || typeof value === "boolean";
}

export class Crashlytics {
  constructor(private readonly tier: FirebaseTier) {}

  private async call(name: string, args?: unknown): Promise<unknown> {
    if (this.tier.kind === "pure") throw unavailable();
    try {
      return await this.tier.call(name, args);
    } catch (error) {
      const mapped = toFirebaseError(error);
      if (mapped.code === CODES.unavailable) throw unavailable();
      throw mapped;
    }
  }

  async log(message: string): Promise<void> {
    await this.call(WIRE.log, { message: `${message}` });
  }

  async setUserId(id: string): Promise<void> {
    if (typeof id !== "string") {
      throw invalidArgument("crashlytics.setUserId needs a string id");
    }
    await this.call(WIRE.setUserId, { id });
  }

  async setAttribute(key: string, value: CustomKeyValue): Promise<void> {
    if (!isCustomValue(value)) {
      throw invalidArgument("crashlytics custom keys take a string, number or boolean");
    }
    await this.call(WIRE.setCustomKey, { key, value });
  }

  async setAttributes(attributes: Record<string, CustomKeyValue>): Promise<void> {
    for (const [key, value] of Object.entries(attributes)) {
      await this.setAttribute(key, value);
    }
  }

  async recordError(input: RecordErrorInput): Promise<void> {
    if (
      typeof input?.code !== "number" ||
      !Number.isFinite(input.code) ||
      typeof input?.message !== "string"
    ) {
      throw invalidArgument(
        "crashlytics.recordError needs a finite number code and a string message",
      );
    }
    const args: { code: number; message: string; stack?: string } = {
      code: input.code,
      message: input.message,
    };
    if (input.stack !== undefined) {
      if (typeof input.stack !== "string") {
        throw invalidArgument("crashlytics.recordError needs the stack as a string");
      }
      args.stack = input.stack;
    }
    await this.call(WIRE.recordError, args);
  }

  async sendUnsentReports(): Promise<void> {
    await this.call(WIRE.sendUnsentReports);
  }

  async didCrashOnPreviousExecution(): Promise<boolean> {
    const reply = (await this.call(WIRE.didCrash)) as { crashed?: unknown } | null;
    if (typeof reply?.crashed !== "boolean") {
      throw new FirebaseError(
        CODES.hostError,
        `\`${WIRE.didCrash}\` answered without a crashed flag`,
      );
    }
    return reply.crashed;
  }
}

export function getCrashlytics(): Crashlytics {
  return new Crashlytics(getApp().tier);
}
