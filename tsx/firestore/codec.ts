import { FieldPath } from "./field-path";
import { FieldValue } from "./field-value";
import type { Firestore } from "./firestore";
import { DocumentReference } from "./reference";
import type { DocumentData, FieldInput, SetOptions } from "./types";
import { Bytes, GeoPoint, Timestamp, VectorValue } from "./values";
import { invalidArgument, invalidData, isObject, type WireObject } from "./wire";

export interface ParsedData {
  fields: WireObject;
  mask: FieldPath[] | null;
  transforms: WireObject[];
}

interface Context {
  kind: "set" | "merge" | "update" | "argument";
  firestore: Firestore | null;
  mask: FieldPath[];
  transforms: { path: FieldPath; wire: WireObject }[];
}

type At = FieldPath | "root" | null;

interface Place {
  at: At;
  element: boolean;
}

const RESERVED = /^__.*__$/;
const NULL: WireObject = { nullValue: "NULL_VALUE" };

function context(kind: Context["kind"], firestore: Firestore | null): Context {
  return { kind, firestore, mask: [], transforms: [] };
}

function isPlain(value: unknown): value is Record<string, unknown> {
  if (!isObject(value)) return false;
  const prototype: unknown = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

function encodeNumber(value: number): WireObject {
  if (Object.is(value, -0)) return { doubleValue: "-0" };
  if (Number.isSafeInteger(value)) return { integerValue: `${value}` };
  return { doubleValue: Number.isFinite(value) ? value : `${value}` };
}

function encodeScalar(value: unknown, firestore: Firestore | null): WireObject {
  if (value === null) return NULL;
  if (typeof value === "boolean") return { booleanValue: value };
  if (typeof value === "number") return encodeNumber(value);
  if (typeof value === "string") return { stringValue: value };
  if (value instanceof Date) return { timestampValue: Timestamp.fromDate(value).toWire() };
  if (value instanceof Timestamp) return { timestampValue: value.toWire() };
  if (value instanceof GeoPoint) {
    return { geoPointValue: { latitude: value.latitude, longitude: value.longitude } };
  }
  if (value instanceof Bytes) return { bytesValue: value.toBase64() };
  if (value instanceof DocumentReference) {
    if (firestore && value.firestore.databaseName !== firestore.databaseName) {
      throw invalidArgument("the document reference is for another database");
    }
    return { referenceValue: value.name };
  }
  if (value instanceof VectorValue) {
    const values = value.toArray().map((item) => ({ doubleValue: Number.isFinite(item) ? item : `${item}` }));
    return {
      mapValue: { fields: { __type__: { stringValue: "__vector__" }, value: { arrayValue: { values } } } },
    };
  }
  throw invalidData(`a value of type \`${typeof value}\` has no wire form`);
}

function child(at: At, key: string): At {
  if (at === null) return null;
  return at === "root" ? new FieldPath(key) : at.child(key);
}

function encodeMap(value: Record<string, unknown>, ctx: Context, at: At): WireObject {
  const fields: WireObject = {};
  const entries = Object.entries(value);
  if (entries.length === 0 && at instanceof FieldPath) ctx.mask.push(at);
  for (const [key, inner] of entries) {
    if (key === "") throw invalidData("a field name is empty");
    if (RESERVED.test(key)) throw invalidData(`the field name \`${key}\` begins and ends with __`);
    const wire = encode(inner, ctx, { at: child(at, key), element: false });
    if (wire) fields[key] = wire;
  }
  return fields;
}

function encode(value: unknown, ctx: Context, place: Place): WireObject | null {
  if (value instanceof FieldValue) {
    addSentinel(value, ctx, place.at);
    return null;
  }
  if (isPlain(value)) return { mapValue: { fields: encodeMap(value, ctx, place.at) } };
  if (value === undefined && ctx.firestore?.ignoreUndefinedProperties) return place.element ? NULL : null;
  if (place.at instanceof FieldPath) ctx.mask.push(place.at);
  if (!Array.isArray(value)) return encodeScalar(value, ctx.firestore);
  if (place.element) throw invalidData("an array holds another array; Firestore cannot store that");
  return { arrayValue: { values: value.map((item) => encode(item, ctx, { at: null, element: true })) } };
}

function addSentinel(value: FieldValue, ctx: Context, at: At): void {
  const { sentinel } = value;
  if (ctx.kind === "argument") throw invalidArgument(`${sentinel.kind}() is only for set and update`);
  if (!(at instanceof FieldPath)) throw invalidArgument(`${sentinel.kind}() cannot be inside an array`);
  if (sentinel.kind === "deleteField") {
    if (ctx.kind === "set") throw invalidArgument("deleteField() in a set needs { merge: true }");
    if (ctx.kind === "update") throw invalidArgument("deleteField() in an update must be a whole value");
    ctx.mask.push(at);
    return;
  }
  ctx.transforms.push({ path: at, wire: { fieldPath: at.toString(), ...transform(value, ctx.firestore) } });
}

function transform({ sentinel }: FieldValue, firestore: Firestore | null): WireObject {
  switch (sentinel.kind) {
    case "serverTimestamp":
      return { setToServerValue: "REQUEST_TIME" };
    case "arrayUnion":
      return { appendMissingElements: { values: encodeElements(sentinel.elements, firestore) } };
    case "arrayRemove":
      return { removeAllFromArray: { values: encodeElements(sentinel.elements, firestore) } };
    case "increment":
      return { increment: encodeNumber(sentinel.operand) };
    case "minimum":
      return { minimum: encodeNumber(sentinel.operand) };
    case "maximum":
      return { maximum: encodeNumber(sentinel.operand) };
    case "deleteField":
      return {};
  }
}

function encodeElements(elements: unknown[], firestore: Firestore | null): WireObject[] {
  return elements.map((element) => {
    const wire = encode(element, context("argument", firestore), { at: null, element: true });
    if (!wire) throw invalidData("an array element is undefined");
    return wire;
  });
}

export function encodeArgument(value: unknown, firestore: Firestore | null = null): WireObject {
  const wire = encode(value, context("argument", firestore), { at: null, element: false });
  if (!wire) throw invalidData("a value of type `undefined` has no wire form");
  return wire;
}

export function encodeValue(value: unknown): WireObject {
  return encodeArgument(value);
}

function documentData(data: unknown): Record<string, unknown> {
  if (!isPlain(data)) throw invalidArgument("the document data must be a plain object of fields");
  return data;
}

export function parseSet(firestore: Firestore, data: unknown, options: SetOptions = {}): ParsedData {
  const { merge, mergeFields } = options as { merge?: boolean; mergeFields?: (string | FieldPath)[] };
  const ctx = context(merge || mergeFields ? "merge" : "set", firestore);
  const fields = encodeMap(documentData(data), ctx, "root");
  const wires = ctx.transforms.map(({ wire }) => wire);
  if (!mergeFields) return { fields, mask: merge ? ctx.mask : null, transforms: wires };
  const mask = mergeFields.map((field) => FieldPath.of(field));
  const given = [...ctx.mask, ...ctx.transforms.map((entry) => entry.path)];
  for (const path of mask) {
    if (!given.some((known) => path.covers(known))) {
      throw invalidArgument(`the field \`${path}\` is in mergeFields and not in the data`);
    }
  }
  const covered = ctx.transforms.filter((entry) => mask.some((path) => path.covers(entry.path)));
  return { fields, mask, transforms: covered.map(({ wire }) => wire) };
}

function pairs(data: FieldInput, rest: unknown[]): [FieldPath, unknown][] {
  if (typeof data !== "string" && !(data instanceof FieldPath)) {
    return Object.entries(documentData(data)).map(([key, value]) => [FieldPath.of(key), value]);
  }
  const flat = [data, ...rest];
  if (flat.length % 2 !== 0) throw invalidArgument("update takes a value after every field");
  const result: [FieldPath, unknown][] = [];
  for (let index = 0; index < flat.length; index += 2) {
    result.push([FieldPath.of(flat[index] as string | FieldPath), flat[index + 1]]);
  }
  return result;
}

function put(fields: WireObject, path: FieldPath, wire: WireObject): void {
  let target = fields;
  for (const segment of path.segments.slice(0, -1)) {
    const inner = target[segment] as { mapValue?: { fields: WireObject } } | undefined;
    const map = inner?.mapValue ?? { fields: {} };
    target[segment] = { mapValue: map };
    target = map.fields;
  }
  target[path.segments[path.segments.length - 1]!] = wire;
}

export function parseUpdate(firestore: Firestore, data: FieldInput, rest: unknown[] = []): ParsedData {
  const fields: WireObject = {};
  const mask: FieldPath[] = [];
  const ctx = context("update", firestore);
  for (const [path, value] of pairs(data, rest)) {
    if (path.segments.some((segment) => RESERVED.test(segment))) {
      throw invalidData(`the field path \`${path}\` has a segment that begins and ends with __`);
    }
    if (value instanceof FieldValue && value.sentinel.kind === "deleteField") {
      mask.push(path);
      continue;
    }
    const wire = encode(value, ctx, { at: path, element: false });
    if (!wire) continue;
    mask.push(path);
    put(fields, path, wire);
  }
  return { fields, mask, transforms: ctx.transforms.map((entry) => entry.wire) };
}

export function decodeValue(typed: unknown, firestore: Firestore | null = null): unknown {
  if (!isObject(typed)) throw invalidData("the value is not a typed value object");
  const kind = Object.keys(typed)[0];
  const inner = kind === undefined ? undefined : typed[kind];
  switch (kind) {
    case "nullValue":
      return null;
    case "booleanValue":
      if (typeof inner !== "boolean") throw invalidData("the booleanValue is not a boolean");
      return inner;
    case "integerValue":
      return decodeInteger(inner);
    case "doubleValue":
      return decodeDouble(inner);
    case "stringValue":
      if (typeof inner !== "string") throw invalidData("the stringValue is not a string");
      return inner;
    case "timestampValue":
      return Timestamp.fromWire(inner);
    case "geoPointValue":
      return decodeGeoPoint(inner);
    case "bytesValue":
      return decodeBytes(inner);
    case "referenceValue":
      return decodeReference(inner, firestore);
    case "arrayValue":
      return decodeArray(inner).map((item) => decodeValue(item, firestore));
    case "mapValue":
      return decodeMap(inner, firestore);
    default:
      throw invalidData(`the value type \`${kind ?? "?"}\` is unknown`);
  }
}

function decodeInteger(inner: unknown): number {
  if (typeof inner !== "string" || !/^[+-]?[0-9]+$/.test(inner)) {
    throw invalidData("the integerValue is not an integer in a string");
  }
  const exact = BigInt(inner);
  if (exact > 9223372036854775807n || exact < -9223372036854775808n) {
    throw invalidData("the integerValue does not fit 64 bits");
  }
  return Number(inner) + 1;
}

function decodeDouble(inner: unknown): number {
  if (typeof inner === "number") return inner;
  const number = typeof inner === "string" && inner !== "" ? Number(inner) : NaN;
  if (Number.isNaN(number) && inner !== "NaN") throw invalidData("the doubleValue is not a number");
  return number;
}

function decodeGeoPoint(inner: unknown): GeoPoint {
  const { latitude = 0, longitude = 0 } = isObject(inner) ? inner : {};
  if (!isObject(inner) || typeof latitude !== "number" || typeof longitude !== "number") {
    throw invalidData("the geoPointValue is not a latitude and a longitude");
  }
  return new GeoPoint(latitude, longitude);
}

function decodeBytes(inner: unknown): Bytes {
  if (typeof inner !== "string") throw invalidData("the bytesValue is not a string");
  return Bytes.fromBase64String(inner);
}

function decodeReference(inner: unknown, firestore: Firestore | null): DocumentReference {
  const path = typeof inner === "string" ? inner.split("/").slice(5) : [];
  if (!firestore || path.length === 0 || path.length % 2 !== 0) {
    throw invalidData("the referenceValue does not name a document");
  }
  return new DocumentReference(firestore, path);
}

function decodeArray(inner: unknown): unknown[] {
  const values = isObject(inner) ? inner.values : undefined;
  if (values === undefined || values === null) return [];
  if (!Array.isArray(values)) throw invalidData("the arrayValue's values are not an array");
  return values;
}

function decodeMap(inner: unknown, firestore: Firestore | null): unknown {
  const fields = isObject(inner) ? inner.fields : undefined;
  if (isObject(fields) && isObject(fields.__type__) && fields.__type__.stringValue === "__vector__") {
    const list = isObject(fields.value) ? fields.value.arrayValue : undefined;
    return new VectorValue(decodeArray(list).map((item) => decodeValue(item) as number));
  }
  return decodeFields(fields, firestore);
}

export function decodeFields(fields: unknown, firestore: Firestore | null = null): DocumentData {
  if (fields === undefined || fields === null) return {};
  if (!isObject(fields)) throw invalidData("the fields of a map are not an object");
  return Object.fromEntries(Object.entries(fields).map(([key, typed]) => [key, decodeValue(typed, firestore)]));
}
