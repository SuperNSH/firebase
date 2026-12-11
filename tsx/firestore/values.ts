import { invalidArgument, invalidData, isObject } from "./wire";

const MIN_SECONDS = -62_135_596_800;
const MAX_SECONDS = 253_402_300_799;

export class Timestamp {
  readonly seconds: number;
  readonly nanoseconds: number;

  constructor(seconds: number, nanoseconds: number) {
    if (!Number.isInteger(seconds) || seconds < MIN_SECONDS || seconds > MAX_SECONDS) {
      throw invalidArgument("Timestamp seconds must be a whole number between the years 1 and 9999");
    }
    if (!Number.isInteger(nanoseconds) || nanoseconds < 0 || nanoseconds >= 1e9) {
      throw invalidArgument("Timestamp nanoseconds must be a whole number from 0 to 999999999");
    }
    this.seconds = seconds;
    this.nanoseconds = nanoseconds;
  }

  static now(): Timestamp {
    return Timestamp.fromMillis(Date.now());
  }

  static fromDate(date: Date): Timestamp {
    return Timestamp.fromMillis(date.getTime());
  }

  static fromMillis(milliseconds: number): Timestamp {
    const seconds = Math.floor(milliseconds / 1000);
    return new Timestamp(seconds, Math.floor((milliseconds - seconds * 1000) * 1e6));
  }

  static fromMicros(microseconds: number): Timestamp {
    const seconds = Math.floor(microseconds / 1e6);
    return new Timestamp(seconds, Math.floor((microseconds - seconds * 1e6) * 1000));
  }

  static fromJSON(json: object): Timestamp {
    const value = tagged(json, "firestore/timestamp/1.0");
    if (typeof value.seconds !== "number" || typeof value.nanoseconds !== "number") {
      throw invalidArgument("the JSON is not a Timestamp");
    }
    return new Timestamp(value.seconds, value.nanoseconds);
  }

  static fromWire(text: unknown): Timestamp {
    const parts =
      typeof text === "string" ? /^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d{1,9}))?(Z|[+-]\d\d:\d\d)$/.exec(text) : null;
    const milliseconds = parts ? Date.parse(parts[1]! + parts[3]!) : NaN;
    if (!parts || Number.isNaN(milliseconds)) throw invalidData("the timestampValue is not an RFC 3339 time");
    return new Timestamp(milliseconds / 1000, Number((parts[2] ?? "").padEnd(9, "0")));
  }

  toDate(): Date {
    return new Date(this.toMillis());
  }

  toMillis(): number {
    return this.seconds * 1000 + this.nanoseconds / 1e6;
  }

  toMicros(): number {
    return this.seconds * 1e6 + Math.floor(this.nanoseconds / 1000);
  }

  compareTo(other: Timestamp): number {
    return Math.sign(this.seconds - other.seconds) || Math.sign(this.nanoseconds - other.nanoseconds);
  }

  isEqual(other: Timestamp): boolean {
    return other instanceof Timestamp && this.compareTo(other) === 0;
  }

  toWire(): string {
    const whole = new Date(this.seconds * 1000).toISOString().slice(0, 19);
    const micros = Math.floor(this.nanoseconds / 1000);
    return `${whole}.${String(micros).padStart(6, "0")}Z`;
  }

  toJSON(): { type: string; seconds: number; nanoseconds: number } {
    return { type: "firestore/timestamp/1.0", seconds: this.seconds, nanoseconds: this.nanoseconds };
  }

  toString(): string {
    return `Timestamp(seconds=${this.seconds}, nanoseconds=${this.nanoseconds})`;
  }

  valueOf(): string {
    const seconds = String(this.seconds - MIN_SECONDS).padStart(12, "0");
    return `${seconds}.${String(this.nanoseconds).padStart(9, "0")}`;
  }
}

export class GeoPoint {
  readonly latitude: number;
  readonly longitude: number;

  constructor(latitude: number, longitude: number) {
    if (!Number.isFinite(latitude) || Math.abs(latitude) > 90) {
      throw invalidArgument("GeoPoint latitude must be a number from -90 to 90");
    }
    if (!Number.isFinite(longitude) || Math.abs(longitude) > 180) {
      throw invalidArgument("GeoPoint longitude must be a number from -180 to 180");
    }
    this.latitude = latitude;
    this.longitude = longitude;
  }

  static fromJSON(json: object): GeoPoint {
    const value = tagged(json, "firestore/geoPoint/1.0");
    if (typeof value.latitude !== "number" || typeof value.longitude !== "number") {
      throw invalidArgument("the JSON is not a GeoPoint");
    }
    return new GeoPoint(value.latitude, value.longitude);
  }

  isEqual(other: GeoPoint): boolean {
    return other instanceof GeoPoint && this.latitude === other.latitude && this.longitude === other.longitude;
  }

  toJSON(): { type: string; latitude: number; longitude: number } {
    return { type: "firestore/geoPoint/1.0", latitude: this.latitude, longitude: this.longitude };
  }
}

export class Bytes {
  private constructor(private readonly base64: string) {}

  static fromBase64String(base64: string): Bytes {
    try {
      return new Bytes(btoa(atob(base64)));
    } catch {
      throw invalidArgument("the text is not base64");
    }
  }

  static fromUint8Array(array: Uint8Array): Bytes {
    let binary = "";
    for (let start = 0; start < array.length; start += 4096) {
      binary += String.fromCharCode(...array.subarray(start, start + 4096));
    }
    return new Bytes(btoa(binary));
  }

  static fromJSON(json: object): Bytes {
    const value = tagged(json, "firestore/bytes/1.0");
    if (typeof value.bytes !== "string") throw invalidArgument("the JSON is not a Bytes");
    return Bytes.fromBase64String(value.bytes);
  }

  toBase64(): string {
    return this.base64;
  }

  toUint8Array(): Uint8Array {
    return Uint8Array.from(atob(this.base64), (char) => char.charCodeAt(0));
  }

  isEqual(other: Bytes): boolean {
    return other instanceof Bytes && this.base64 === other.base64;
  }

  toJSON(): { type: string; bytes: string } {
    return { type: "firestore/bytes/1.0", bytes: this.base64 };
  }

  toString(): string {
    return `Bytes(base64: ${this.base64})`;
  }
}

export class VectorValue {
  private readonly values: readonly number[];

  constructor(values: number[] = []) {
    if (!Array.isArray(values) || values.some((value) => typeof value !== "number")) {
      throw invalidArgument("a vector is an array of numbers");
    }
    this.values = [...values];
  }

  static fromJSON(json: object): VectorValue {
    const { vectorValues } = tagged(json, "firestore/vectorValue/1.0");
    if (!Array.isArray(vectorValues)) throw invalidArgument("the JSON is not a VectorValue");
    return new VectorValue(vectorValues as number[]);
  }

  toArray(): number[] {
    return [...this.values];
  }

  isEqual(other: VectorValue): boolean {
    return (
      other instanceof VectorValue &&
      this.values.length === other.values.length &&
      this.values.every((value, index) => value === other.values[index])
    );
  }

  toJSON(): { type: string; vectorValues: number[] } {
    return { type: "firestore/vectorValue/1.0", vectorValues: this.toArray() };
  }
}

export function vector(values?: number[]): VectorValue {
  return new VectorValue(values);
}

function tagged(json: unknown, type: string): Record<string, unknown> {
  if (!isObject(json) || json.type !== type) throw invalidArgument(`the JSON is not a ${type}`);
  return json;
}
