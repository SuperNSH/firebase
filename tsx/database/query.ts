import { CODES, FirebaseError } from "../core/error";
import { compareNames, compareNodes, EMPTY, joinPath, NAMES, Node, nodeFromJson, parsePath } from "./node";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export const ORDER_KEY = "$key";
export const ORDER_VALUE = "$value";
export const ORDER_PRIORITY = "$priority";

export type Order =
  | { kind: "child"; key: string }
  | { kind: "key" }
  | { kind: "value" }
  | { kind: "priority" };

export function orderParam(order: Order): string {
  if (order.kind === "key") return ORDER_KEY;
  if (order.kind === "value") return ORDER_VALUE;
  if (order.kind === "priority") return ORDER_PRIORITY;
  return order.key;
}

export function parseOrder(orderBy: string): Order {
  if (orderBy === ORDER_KEY) return { kind: "key" };
  if (orderBy === ORDER_VALUE) return { kind: "value" };
  if (orderBy === ORDER_PRIORITY) return { kind: "priority" };
  return { kind: "child", key: orderBy };
}

export interface QueryParams {
  orderBy?: string;
  startAt?: Json;
  startAfter?: Json;
  startKey?: string;
  endAt?: Json;
  endBefore?: Json;
  endKey?: string;
  equalTo?: Json;
  limitToFirst?: number;
  limitToLast?: number;
}

export function isEmptyQuery(query: QueryParams): boolean {
  return Object.values(query).every((value) => value === undefined);
}

export function loadsEverything(query: QueryParams): boolean {
  return isEmptyQuery({ ...query, orderBy: undefined });
}

export function orderOf(query: QueryParams): Order {
  return parseOrder(query.orderBy ?? ORDER_PRIORITY);
}

function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

export function validateQuery(query: QueryParams): void {
  const count = (...values: unknown[]) => values.filter((value) => value !== undefined).length;
  if (count(query.limitToFirst, query.limitToLast) > 1) {
    throw invalid("limitToFirst and limitToLast cannot combine");
  }
  for (const limit of [query.limitToFirst, query.limitToLast]) {
    if (limit !== undefined && !(Number.isInteger(limit) && limit > 0)) throw invalid("a limit is a positive integer");
  }
  if (count(query.startAt, query.startAfter, query.equalTo) > 1) throw invalid("a query has one start");
  if (count(query.endAt, query.endBefore, query.equalTo) > 1) throw invalid("a query has one end");
  const order = orderOf(query);
  for (const bound of [query.startAt, query.startAfter, query.endAt, query.endBefore, query.equalTo]) {
    if (bound === undefined) continue;
    if (order.kind === "key" && typeof bound !== "string") throw invalid("a query ordered by key is bound by a string");
    if (typeof bound === "object" && bound !== null) throw invalid("a query is bound by a string, number, boolean or null");
    if (typeof bound === "number" && !Number.isFinite(bound)) throw invalid("a query is bound by a finite number");
  }
  if (order.kind === "key" && count(query.startKey, query.endKey) > 0) {
    throw invalid("a query ordered by key takes no second key");
  }
}

export function encodeQuery(query: QueryParams): [string, string][] {
  validateQuery(query);
  if (isEmptyQuery(query)) return [];
  const params: [string, string][] = [["orderBy", encodeComponent(JSON.stringify(query.orderBy ?? ORDER_PRIORITY))]];
  for (const [name, value, key] of [
    ["startAt", query.startAt, query.startKey],
    ["startAfter", query.startAfter, query.startKey],
    ["endAt", query.endAt, query.endKey],
    ["endBefore", query.endBefore, query.endKey],
    ["equalTo", query.equalTo, query.startKey],
  ] as const) {
    if (value === undefined) continue;
    const bound = key === undefined ? JSON.stringify(value) : `${JSON.stringify(value)},${JSON.stringify(key)}`;
    params.push([name, encodeComponent(bound)]);
  }
  if (query.limitToFirst !== undefined) params.push(["limitToFirst", `${query.limitToFirst}`]);
  if (query.limitToLast !== undefined) params.push(["limitToLast", `${query.limitToLast}`]);
  return params;
}

interface Bound {
  value: Json;
  key: string | undefined;
  inclusive: boolean;
}

function startOf(query: QueryParams): Bound | null {
  const value = query.equalTo ?? query.startAt ?? query.startAfter;
  const bounded = [query.equalTo, query.startAt, query.startAfter].some((bound) => bound !== undefined);
  if (!bounded) return null;
  const inclusive = query.startAfter === undefined;
  const pastEveryKey = !inclusive && orderOf(query).kind !== "key" ? NAMES.max : undefined;
  return { value: value ?? null, key: query.startKey ?? pastEveryKey, inclusive };
}

function endOf(query: QueryParams): Bound | null {
  const value = query.equalTo ?? query.endAt ?? query.endBefore;
  const bounded = [query.equalTo, query.endAt, query.endBefore].some((bound) => bound !== undefined);
  if (!bounded) return null;
  const inclusive = query.endBefore === undefined;
  const beforeEveryKey = !inclusive && orderOf(query).kind !== "key" ? NAMES.min : undefined;
  return { value: value ?? null, key: query.endKey ?? beforeEveryKey, inclusive };
}

export function wireQuery(query: QueryParams): { [key: string]: Json } {
  const wire: { [key: string]: Json } = {};
  const start = startOf(query);
  if (start) {
    wire.sp = start.value;
    if (start.key !== undefined) wire.sn = start.key;
    wire.sin = start.inclusive;
  }
  const end = endOf(query);
  if (end) {
    wire.ep = end.value;
    if (end.key !== undefined) wire.en = end.key;
    wire.ein = end.inclusive;
  }
  const limit = query.limitToFirst ?? query.limitToLast;
  if (limit !== undefined) {
    wire.l = limit;
    wire.vf = query.limitToFirst !== undefined ? "l" : "r";
  }
  const order = orderOf(query);
  if (order.kind === "key") wire.i = ".key";
  if (order.kind === "value") wire.i = ".value";
  if (order.kind === "child") wire.i = joinPath(parsePath(order.key)).slice(1);
  return wire;
}

export function queryId(query: QueryParams): string {
  return wireId(wireQuery(query));
}

export function wireId(wire: { [key: string]: Json }): string {
  const entries = Object.entries(wire).sort(([a], [b]) => (a < b ? -1 : 1));
  return entries.length === 0 ? "default" : JSON.stringify(Object.fromEntries(entries));
}

function sortNode(order: Order, node: Node): Node {
  if (order.kind === "child") return node.at(parsePath(order.key));
  return order.kind === "priority" ? node.child(".priority") : node;
}

export type Entry = [key: string, node: Node];

export function compareEntries(query: QueryParams): (a: Entry, b: Entry) => number {
  const order = orderOf(query);
  if (order.kind === "key") return (a, b) => compareNames(a[0], b[0]);
  return (a, b) => compareNodes(sortNode(order, a[1]), sortNode(order, b[1])) || compareNames(a[0], b[0]);
}

export function movesBetween(query: QueryParams, before: Node, after: Node): boolean {
  const order = orderOf(query);
  return order.kind !== "key" && compareNodes(sortNode(order, before), sortNode(order, after)) !== 0;
}

export function sortedEntries(query: QueryParams, node: Node): Entry[] {
  return [...node.children].sort(compareEntries(query));
}

function compareToBound(order: Order, [key, node]: Entry, bound: Bound, openKey: string): number {
  if (order.kind === "key") return compareNames(key, String(bound.value));
  return (
    compareNodes(sortNode(order, node), nodeFromJson(bound.value)) || compareNames(key, bound.key ?? openKey)
  );
}

export function select(query: QueryParams, node: Node): Node {
  if (loadsEverything(query)) return node;
  const order = orderOf(query);
  const [start, end] = [startOf(query), endOf(query)];
  let entries = sortedEntries(query, node).filter((entry) => {
    if (start) {
      const side = compareToBound(order, entry, start, NAMES.min);
      if (side < 0 || (side === 0 && !start.inclusive)) return false;
    }
    if (!end) return true;
    const side = compareToBound(order, entry, end, NAMES.max);
    return side < 0 || (side === 0 && end.inclusive);
  });
  if (query.limitToFirst !== undefined) entries = entries.slice(0, query.limitToFirst);
  if (query.limitToLast !== undefined) entries = entries.slice(-query.limitToLast);
  if (entries.length === 0) return EMPTY;
  return entries.length === node.children.size ? node : new Node(null, null, new Map(entries));
}

export function sortChildren(root: Json, order: Order): Json {
  if (root === null || typeof root !== "object" || Array.isArray(root)) return root;
  const entries = Object.entries(root);
  const byKey = order.kind === "key" || order.kind === "priority";
  entries.sort((a, b) => {
    if (byKey) return compareNames(a[0], b[0]);
    return compareValues(childValue(a[1], order), childValue(b[1], order)) || compareNames(a[0], b[0]);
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
