import { Timestamp } from "./values";
import { isObject, type WireObject } from "./wire";

const NULL_ORDER = 0;
const NUMBER_ORDER = 2;
const VECTOR = "__vector__";

function sign(value: number): number {
  return value < 0 ? -1 : value > 0 ? 1 : 0;
}

function mapFields(value: WireObject): WireObject {
  const map = value.mapValue;
  return isObject(map) && isObject(map.fields) ? map.fields : {};
}

function arrayValues(value: WireObject): WireObject[] {
  const array = value.arrayValue;
  return isObject(array) && Array.isArray(array.values) ? array.values.filter(isObject) : [];
}

function isVector(value: WireObject): boolean {
  const type = mapFields(value).__type__;
  return isObject(value.mapValue) && isObject(type) && type.stringValue === VECTOR;
}

function vectorValues(value: WireObject): WireObject[] {
  const inner = mapFields(value).value;
  return isObject(inner) ? arrayValues(inner) : [];
}

export function typeOrder(value: WireObject): number {
  if ("nullValue" in value) return NULL_ORDER;
  if ("booleanValue" in value) return 1;
  if ("integerValue" in value || "doubleValue" in value) return NUMBER_ORDER;
  if ("timestampValue" in value) return 3;
  if ("stringValue" in value) return 5;
  if ("bytesValue" in value) return 6;
  if ("referenceValue" in value) return 7;
  if ("geoPointValue" in value) return 8;
  if ("arrayValue" in value) return 9;
  if (isVector(value)) return 10;
  return 11;
}

export function isNull(value: WireObject | undefined): boolean {
  return value !== undefined && typeOrder(value) === NULL_ORDER;
}

export function isNumber(value: WireObject | undefined): value is WireObject {
  return value !== undefined && typeOrder(value) === NUMBER_ORDER;
}

export function isNaNValue(value: WireObject | undefined): boolean {
  return value !== undefined && "doubleValue" in value && Number.isNaN(numberOf(value));
}

export function numberOf(value: WireObject): number {
  const raw = "integerValue" in value ? value.integerValue : value.doubleValue;
  return typeof raw === "number" ? raw : Number(raw);
}

function compareDoubles(left: number, right: number): number {
  if (Number.isNaN(left)) return Number.isNaN(right) ? 0 : -1;
  if (Number.isNaN(right)) return 1;
  return sign(left - right);
}

function compareIntegers(left: string, right: string): number {
  const negative = (text: string) => text.startsWith("-");
  const digits = (text: string) => text.replace(/^[-+]/, "").replace(/^0+(?=\d)/, "");
  const [a, b] = [digits(left), digits(right)];
  const zero = (text: string) => text === "0";
  const [na, nb] = [negative(left) && !zero(a), negative(right) && !zero(b)];
  if (na !== nb) return na ? -1 : 1;
  const magnitude = sign(a.length - b.length) || (a < b ? -1 : a > b ? 1 : 0);
  return na ? -magnitude : magnitude;
}

function compareNumbers(left: WireObject, right: WireObject): number {
  if ("integerValue" in left && "integerValue" in right) {
    return compareIntegers(String(left.integerValue), String(right.integerValue));
  }
  return compareDoubles(numberOf(left), numberOf(right));
}

export function compareStrings(left: string, right: string): number {
  const length = Math.min(left.length, right.length);
  for (let index = 0; index < length; index++) {
    if (left.charCodeAt(index) !== right.charCodeAt(index)) {
      return sign(left.codePointAt(index)! - right.codePointAt(index)!);
    }
  }
  return sign(left.length - right.length);
}

export function compareTimes(left: unknown, right: unknown): number {
  try {
    return Timestamp.fromWire(left).compareTo(Timestamp.fromWire(right));
  } catch {
    return compareStrings(String(left), String(right));
  }
}

function compareBytes(left: unknown, right: unknown): number {
  const binary = (value: unknown) => {
    try {
      return atob(String(value));
    } catch {
      return String(value);
    }
  };
  const [a, b] = [binary(left), binary(right)];
  return a < b ? -1 : a > b ? 1 : 0;
}

function compareReferences(left: unknown, right: unknown): number {
  const [a, b] = [String(left).split("/"), String(right).split("/")];
  for (let index = 0; index < Math.min(a.length, b.length); index++) {
    const compared = compareStrings(a[index]!, b[index]!);
    if (compared !== 0) return compared;
  }
  return sign(a.length - b.length);
}

function compareGeoPoints(left: unknown, right: unknown): number {
  const part = (point: unknown, name: string) => (isObject(point) ? Number(point[name] ?? 0) : 0);
  return (
    compareDoubles(part(left, "latitude"), part(right, "latitude")) ||
    compareDoubles(part(left, "longitude"), part(right, "longitude"))
  );
}

function compareLists(left: WireObject[], right: WireObject[]): number {
  for (let index = 0; index < Math.min(left.length, right.length); index++) {
    const compared = compareValues(left[index]!, right[index]!);
    if (compared !== 0) return compared;
  }
  return sign(left.length - right.length);
}

function compareMaps(left: WireObject, right: WireObject): number {
  const [a, b] = [mapFields(left), mapFields(right)];
  const [keysA, keysB] = [Object.keys(a).sort(compareStrings), Object.keys(b).sort(compareStrings)];
  for (let index = 0; index < Math.min(keysA.length, keysB.length); index++) {
    const keys = compareStrings(keysA[index]!, keysB[index]!);
    if (keys !== 0) return keys;
    const values = compareValues(a[keysA[index]!] as WireObject, b[keysB[index]!] as WireObject);
    if (values !== 0) return values;
  }
  return sign(keysA.length - keysB.length);
}

export function compareValues(left: WireObject, right: WireObject): number {
  const result = compareTyped(left, right);
  return result === 0 ? 0 : result;
}

function compareTyped(left: WireObject, right: WireObject): number {
  const order = typeOrder(left);
  const types = sign(order - typeOrder(right));
  if (types !== 0) return types;
  switch (order) {
    case NULL_ORDER:
      return 0;
    case 1:
      return sign(Number(Boolean(left.booleanValue)) - Number(Boolean(right.booleanValue)));
    case NUMBER_ORDER:
      return compareNumbers(left, right);
    case 3:
      return compareTimes(left.timestampValue, right.timestampValue);
    case 5:
      return compareStrings(String(left.stringValue), String(right.stringValue));
    case 6:
      return compareBytes(left.bytesValue, right.bytesValue);
    case 7:
      return compareReferences(left.referenceValue, right.referenceValue);
    case 8:
      return compareGeoPoints(left.geoPointValue, right.geoPointValue);
    case 9:
      return compareLists(arrayValues(left), arrayValues(right));
    case 10: {
      const [a, b] = [vectorValues(left), vectorValues(right)];
      return sign(a.length - b.length) || compareLists(a, b);
    }
    default:
      return compareMaps(left, right);
  }
}

export function valuesEqual(left: WireObject, right: WireObject): boolean {
  return compareValues(left, right) === 0;
}

export function listOf(value: WireObject | undefined): WireObject[] | null {
  return value !== undefined && "arrayValue" in value ? arrayValues(value) : null;
}

export function canonical(value: unknown): string {
  return JSON.stringify(value, (_, inner: unknown) =>
    isObject(inner) ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => (a < b ? -1 : 1))) : inner,
  );
}
