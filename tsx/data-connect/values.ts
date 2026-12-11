import { DataConnectError, DataConnectErrorCode } from "./error";

export type Serializer<Variables> = (variables: Variables) => string;
export type Deserializer<Data> = (json: string) => Data;

function codecFailed(message: string): DataConnectError {
  return new DataConnectError(DataConnectErrorCode.codecFailed, message);
}

export function emptySerializer(_variables?: unknown): string {
  return "";
}

export function defaultSerializer(value: { toJson(): unknown } | { toJSON(): unknown }): unknown {
  return "toJson" in value ? value.toJson() : value.toJSON();
}

export function listSerializer<T>(serializer: (item: T) => unknown): (items: T[]) => unknown[] {
  return (items) => items.map((item) => serializer(item));
}

export function listDeserializer<T>(deserializer: (item: unknown) => T): (items: unknown[]) => T[] {
  return (items) => items.map((item) => deserializer(item));
}

export function nativeToJson(value: unknown): boolean | number | string {
  if (typeof value === "boolean" || typeof value === "string") return value;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "bigint") return value.toString();
  if (value instanceof Date && !Number.isNaN(value.getTime())) {
    const pad = (part: number, width: number) => String(part).padStart(width, "0");
    return `${pad(value.getFullYear(), 4)}-${pad(value.getMonth() + 1, 2)}-${pad(value.getDate(), 2)}`;
  }
  throw codecFailed(`a ${typeof value} has no JSON form here`);
}

export interface NativeTypes {
  boolean: boolean;
  number: number;
  bigint: bigint;
  string: string;
  date: Date;
}

export function nativeFromJson<Type extends keyof NativeTypes>(input: unknown, type: Type): NativeTypes[Type] {
  return readNative(input, type) as NativeTypes[Type];
}

function readNative(input: unknown, type: keyof NativeTypes): unknown {
  const isInteger = typeof input === "string" && /^-?\d+$/.test(input);
  switch (type) {
    case "boolean":
    case "string":
      if (typeof input === type) return input;
      break;
    case "number":
      if (typeof input === "number") return input;
      if (isInteger && Number.isSafeInteger(Number(input))) return Number(input);
      break;
    case "bigint":
      if (isInteger || Number.isSafeInteger(input)) return BigInt(input as string | number);
      break;
    case "date": {
      const date = typeof input === "string" ? new Date(input) : null;
      if (date && !Number.isNaN(date.getTime())) return date;
      break;
    }
  }
  throw codecFailed(`a ${input === null ? "null" : typeof input} is not a ${type}`);
}

export class AnyValue {
  constructor(public value: unknown) {}

  static fromJson(json: unknown): AnyValue {
    return new AnyValue(json);
  }

  toJson(): unknown {
    return plain(this.value);
  }

  toJSON(): unknown {
    return this.toJson();
  }
}

function plain(value: unknown): unknown {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(plain);
  const coded = value as { toJson?: unknown; toJSON?: unknown };
  if (typeof coded.toJson === "function") return coded.toJson();
  if (typeof coded.toJSON === "function") return coded.toJSON();
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, plain(item)]));
}

export const OptionalState = { unset: "unset", set: "set" } as const;
export type OptionalState = (typeof OptionalState)[keyof typeof OptionalState];

export class Optional<T> {
  private current: T | null = null;
  private assigned = false;

  constructor(
    private readonly deserializer: (json: unknown) => T = (json) => json as T,
    private readonly serializer: (value: T) => unknown = (value) => value,
  ) {}

  static of<T>(value: T | null): Optional<T> {
    const optional = new Optional<T>();
    optional.value = value;
    return optional;
  }

  get state(): OptionalState {
    return this.assigned ? OptionalState.set : OptionalState.unset;
  }

  get value(): T | null {
    return this.current;
  }

  set value(value: T | null) {
    this.current = value;
    this.assigned = true;
  }

  fromJson(json: unknown): void {
    if (json === undefined) return;
    this.value = json === null ? null : this.deserializer(json);
  }

  toJson(): unknown {
    if (!this.assigned) return undefined;
    return this.current === null ? null : this.serializer(this.current);
  }

  toJSON(): unknown {
    return this.toJson();
  }
}

const TIMESTAMP = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{0,9}))?(Z|[+-]\d{2}:\d{2})$/;

export class Timestamp {
  constructor(
    readonly seconds: number,
    readonly nanoseconds: number,
  ) {}

  static fromDate(date: Date): Timestamp {
    const seconds = Math.floor(date.getTime() / 1000);
    return new Timestamp(seconds, (date.getTime() - seconds * 1000) * 1_000_000);
  }

  static fromJson(text: string): Timestamp {
    const match = TIMESTAMP.exec(text);
    if (!match) throw codecFailed("the text is not a timestamp");
    const [year, month, day, hour, minute, second] = match.slice(1, 7).map(Number) as [number, number, number, number, number, number];
    const date = new Date(0);
    date.setUTCFullYear(year, month - 1, day);
    const isDate = date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
    if (!isDate || hour > 23 || minute > 59 || second > 59) throw codecFailed("the text is not a timestamp");
    const zone = match[8] as string;
    const [offsetHours, offsetMinutes] = zone === "Z" ? [0, 0] : [Number(zone.slice(1, 3)), Number(zone.slice(4, 6))];
    const offset = (offsetHours * 60 + offsetMinutes) * (zone.startsWith("-") ? -60 : 60);
    const seconds = date.getTime() / 1000 + hour * 3600 + minute * 60 + second - offset;
    return new Timestamp(seconds, Number((match[7] ?? "").padEnd(9, "0")));
  }

  toDate(): Date {
    return new Date(this.seconds * 1000 + Math.floor(this.nanoseconds / 1_000_000));
  }

  toJson(): string {
    const text = new Date(this.seconds * 1000).toISOString();
    if (this.nanoseconds === 0) return text;
    return `${text.slice(0, -5)}.${String(this.nanoseconds).padStart(9, "0")}Z`;
  }

  toJSON(): string {
    return this.toJson();
  }
}

export function toVariables<Variables>(
  variables: Variables | undefined | null,
  serializer: Serializer<Variables> | undefined,
): unknown {
  if (variables === undefined || variables === null) return undefined;
  const text = serializer ? serializer(variables) : JSON.stringify(variables, wideIntegers);
  return text ? JSON.parse(text) : undefined;
}

function wideIntegers(_key: string, value: unknown): unknown {
  return typeof value === "bigint" ? value.toString() : value;
}

export function canonicalJson(value: unknown): string {
  return JSON.stringify(value, (_, item: unknown) => {
    if (typeof item !== "object" || item === null || Array.isArray(item)) return item;
    return Object.fromEntries(Object.entries(item).sort(([a], [b]) => (a < b ? -1 : 1)));
  });
}
