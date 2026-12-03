import { CODES, FirebaseError } from "../core/error";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export const ORDER_KEY = "$key";
export const ORDER_VALUE = "$value";

export type Order =
  | { kind: "child"; key: string }
  | { kind: "key" }
  | { kind: "value" };

export function orderParam(order: Order): string {
  if (order.kind === "key") return ORDER_KEY;
  if (order.kind === "value") return ORDER_VALUE;
  return order.key;
}

export function parseOrder(orderBy: string): Order {
  if (orderBy === ORDER_KEY) return { kind: "key" };
  if (orderBy === ORDER_VALUE) return { kind: "value" };
  return { kind: "child", key: orderBy };
}

export interface QueryParams {
  orderBy?: string;
  startAt?: Json;
  endAt?: Json;
  equalTo?: Json;
  limitToFirst?: number;
  limitToLast?: number;
}

export function isEmptyQuery(query: QueryParams): boolean {
  return (
    query.orderBy === undefined &&
    query.startAt === undefined &&
    query.endAt === undefined &&
    query.equalTo === undefined &&
    query.limitToFirst === undefined &&
    query.limitToLast === undefined
  );
}

export function validateQuery(query: QueryParams): void {
  const filtered =
    query.startAt !== undefined ||
    query.endAt !== undefined ||
    query.equalTo !== undefined ||
    query.limitToFirst !== undefined ||
    query.limitToLast !== undefined;
  if (filtered && query.orderBy === undefined) {
    throw new FirebaseError(
      CODES.invalidArgument,
      "a query filter needs orderBy (orderByChild, orderByKey or orderByValue)",
    );
  }
  if (query.limitToFirst !== undefined && query.limitToLast !== undefined) {
    throw new FirebaseError(CODES.invalidArgument, "limitToFirst and limitToLast cannot combine");
  }
}

export function encodeQuery(query: QueryParams): [string, string][] {
  validateQuery(query);
  const params: [string, string][] = [];
  if (query.orderBy !== undefined) {
    params.push(["orderBy", encodeComponent(JSON.stringify(query.orderBy))]);
  }
  for (const [name, value] of [
    ["startAt", query.startAt],
    ["endAt", query.endAt],
    ["equalTo", query.equalTo],
  ] as const) {
    if (value !== undefined) params.push([name, encodeComponent(JSON.stringify(value))]);
  }
  if (query.limitToFirst !== undefined) params.push(["limitToFirst", `${query.limitToFirst}`]);
  if (query.limitToLast !== undefined) params.push(["limitToLast", `${query.limitToLast}`]);
  return params;
}

export function sortChildren(root: Json, order: Order): Json {
  if (root === null || typeof root !== "object" || Array.isArray(root)) return root;
  const entries = Object.entries(root);
  const byKey = order.kind === "key";
  entries.sort((a, b) => {
    if (byKey) return compareKeys(a[0], b[0]);
    return compareValues(childValue(a[1], order), childValue(b[1], order));
  });
  return Object.fromEntries(entries);
}

function childValue(value: Json, order: Order): Json {
  if (order.kind !== "child") return value;
  let at = value;
  for (const part of order.key.split("/")) {
    at =
      at !== null && typeof at === "object" && !Array.isArray(at) && Object.hasOwn(at, part)
        ? at[part]
        : null;
  }
  return at;
}

export function compareValues(a: Json, b: Json): number {
  const rank = (value: Json): number => {
    if (value === null) return 0;
    if (typeof value === "boolean") return value ? 2 : 1;
    if (typeof value === "number") return 3;
    if (typeof value === "string") return 4;
    return 5;
  };
  const byRank = rank(a) - rank(b);
  if (byRank !== 0) return byRank;
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "string" && typeof b === "string") return a < b ? -1 : a > b ? 1 : 0;
  return 0;
}

function compareKeys(a: string, b: string): number {
  const aInt = asInt32(a);
  const bInt = asInt32(b);
  if (aInt !== null && bInt !== null) return aInt - bInt;
  if (aInt !== null) return -1;
  if (bInt !== null) return 1;
  return a < b ? -1 : a > b ? 1 : 0;
}

function asInt32(key: string): number | null {
  const parsed = Number(key);
  return Number.isInteger(parsed) && parsed >= -2147483648 && parsed <= 2147483647 ? parsed : null;
}

export function encodeComponent(value: string): string {
  let out = "";
  for (const byte of new TextEncoder().encode(value)) {
    if (
      (byte >= 0x41 && byte <= 0x5a) ||
      (byte >= 0x61 && byte <= 0x7a) ||
      (byte >= 0x30 && byte <= 0x39) ||
      byte === 0x2d ||
      byte === 0x5f ||
      byte === 0x2e ||
      byte === 0x7e
    ) {
      out += String.fromCharCode(byte);
    } else {
      out += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
    }
  }
  return out;
}
