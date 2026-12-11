import type { ValueSource as Source } from "./types";

const TRUE_VALUES = ["1", "true", "t", "yes", "y", "on"];

export const LastFetchStatus = {
  SUCCESS: "success",
  FAILURE: "failure",
  THROTTLED: "throttled",
  NO_FETCH_YET: "no_fetch_yet",
} as const;

export const ValueSource = {
  REMOTE: "remote",
  DEFAULT: "default",
  STATIC: "static",
} as const;

export class RemoteConfigValue {
  constructor(
    private readonly value: string,
    private readonly source: Source,
  ) {}

  getSource(): Source {
    return this.source;
  }

  asString(): string {
    return this.value;
  }

  asBoolean(): boolean {
    return this.source !== "static" && TRUE_VALUES.includes(this.value.toLowerCase());
  }

  asNumber(): number {
    const parsed = this.source === "static" ? 0 : Number(this.value);
    return Number.isFinite(parsed) ? parsed : 0;
  }
}

export const STATIC_VALUE = new RemoteConfigValue("", "static");

export function own<T>(record: Record<string, T> | null | undefined, key: string): T | undefined {
  return record && Object.prototype.hasOwnProperty.call(record, key) ? record[key] : undefined;
}
