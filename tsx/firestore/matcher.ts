import {
  compareStrings,
  compareValues,
  isNaNValue,
  isNull,
  listOf,
  typeOrder,
  valuesEqual,
} from "./order";
import { isObject, type WireObject } from "./wire";

export interface LiveDoc {
  path: string;
  fields: WireObject;
  createTime: string | null;
  updateTime: string | null;
}

export interface DocumentTarget {
  document: string;
}

export interface QueryTarget {
  parent: string;
  query: WireObject;
  limitToLast: boolean;
}

export type LiveTarget = DocumentTarget | QueryTarget;

interface Order {
  field: string;
  descending: boolean;
}

const DOCUMENT_ID = "__name__";
const INEQUALITIES = ["LESS_THAN", "LESS_THAN_OR_EQUAL", "GREATER_THAN", "GREATER_THAN_OR_EQUAL", "NOT_EQUAL", "NOT_IN"];

export function splitServerPath(path: string): string[] {
  const segments: string[] = [];
  let segment = "";
  let quoted = false;
  for (let index = 0; index < path.length; index++) {
    const char = path[index]!;
    if (quoted && char === "\\") {
      segment += path[++index] ?? "";
    } else if (char === "`") {
      quoted = !quoted;
    } else if (char === "." && !quoted) {
      segments.push(segment);
      segment = "";
    } else {
      segment += char;
    }
  }
  segments.push(segment);
  return segments;
}

export function valueAt(fields: WireObject, segments: readonly string[]): WireObject | undefined {
  let current: unknown = fields;
  let found: unknown;
  for (const segment of segments) {
    if (!isObject(current) || !Object.hasOwn(current, segment)) return undefined;
    found = current[segment];
    current = isObject(found) && isObject(found.mapValue) ? (found.mapValue.fields ?? {}) : undefined;
  }
  return isObject(found) ? found : undefined;
}

function fieldOf(doc: LiveDoc, field: string, databaseName: string): WireObject | undefined {
  if (field === DOCUMENT_ID) return { referenceValue: `${databaseName}/documents/${doc.path}` };
  return valueAt(doc.fields, splitServerPath(field));
}

function fieldPathOf(reference: unknown): string {
  return isObject(reference) && typeof reference.fieldPath === "string" ? reference.fieldPath : "";
}

function inequalityFields(filter: unknown, found: string[]): string[] {
  if (!isObject(filter)) return found;
  if (isObject(filter.compositeFilter) && Array.isArray(filter.compositeFilter.filters)) {
    for (const inner of filter.compositeFilter.filters) inequalityFields(inner, found);
  }
  if (isObject(filter.fieldFilter) && INEQUALITIES.includes(String(filter.fieldFilter.op))) {
    const field = fieldPathOf(filter.fieldFilter.field);
    if (field !== DOCUMENT_ID && !found.includes(field)) found.push(field);
  }
  return found;
}

function ordersOf(query: WireObject): Order[] {
  const explicit = (Array.isArray(query.orderBy) ? query.orderBy : []).filter(isObject).map((order) => ({
    field: fieldPathOf(order.field),
    descending: order.direction === "DESCENDING",
  }));
  const descending = explicit[explicit.length - 1]?.descending ?? false;
  const orders = [...explicit];
  const has = (field: string) => orders.some((order) => order.field === field);
  for (const field of inequalityFields(query.where, []).sort(compareStrings)) {
    if (!has(field)) orders.push({ field, descending });
  }
  if (!has(DOCUMENT_ID)) orders.push({ field: DOCUMENT_ID, descending });
  return orders;
}

function compareByOrders(orders: Order[], left: LiveDoc, right: LiveDoc, databaseName: string): number {
  for (const { field, descending } of orders) {
    const a = fieldOf(left, field, databaseName) ?? { nullValue: null };
    const b = fieldOf(right, field, databaseName) ?? { nullValue: null };
    const compared = compareValues(a, b);
    if (compared !== 0) return descending ? -compared : compared;
  }
  return 0;
}

function compareToBound(orders: Order[], values: unknown[], doc: LiveDoc, databaseName: string): number {
  for (let index = 0; index < values.length && index < orders.length; index++) {
    const { field, descending } = orders[index]!;
    const value = values[index];
    const own = fieldOf(doc, field, databaseName);
    if (!isObject(value) || own === undefined) continue;
    const compared = compareValues(own, value);
    if (compared !== 0) return descending ? -compared : compared;
  }
  return 0;
}

function fieldFilterMatches(filter: WireObject, doc: LiveDoc, databaseName: string): boolean {
  const own = fieldOf(doc, fieldPathOf(filter.field), databaseName);
  const value = isObject(filter.value) ? filter.value : { nullValue: null };
  const values = listOf(value) ?? [];
  const contains = (list: WireObject[], item: WireObject) => list.some((known) => valuesEqual(known, item));
  if (own === undefined) return false;
  const comparable = typeOrder(own) === typeOrder(value);
  const compared = compareValues(own, value);
  switch (filter.op) {
    case "EQUAL":
      return comparable && compared === 0;
    case "NOT_EQUAL":
      return !isNull(own) && compared !== 0;
    case "LESS_THAN":
      return comparable && compared < 0;
    case "LESS_THAN_OR_EQUAL":
      return comparable && compared <= 0;
    case "GREATER_THAN":
      return comparable && compared > 0;
    case "GREATER_THAN_OR_EQUAL":
      return comparable && compared >= 0;
    case "ARRAY_CONTAINS":
      return contains(listOf(own) ?? [], value);
    case "ARRAY_CONTAINS_ANY":
      return (listOf(own) ?? []).some((item) => contains(values, item));
    case "IN":
      return contains(values, own);
    case "NOT_IN":
      return !contains(values, { nullValue: null }) && !isNull(own) && !contains(values, own);
    default:
      return false;
  }
}

function unaryFilterMatches(filter: WireObject, doc: LiveDoc, databaseName: string): boolean {
  const own = fieldOf(doc, fieldPathOf(filter.field), databaseName);
  switch (filter.op) {
    case "IS_NULL":
      return isNull(own);
    case "IS_NAN":
      return isNaNValue(own);
    case "IS_NOT_NULL":
      return own !== undefined && !isNull(own);
    case "IS_NOT_NAN":
      return own !== undefined && !isNull(own) && !isNaNValue(own);
    default:
      return false;
  }
}

function filterMatches(filter: unknown, doc: LiveDoc, databaseName: string): boolean {
  if (!isObject(filter)) return true;
  if (isObject(filter.compositeFilter)) {
    const inner = Array.isArray(filter.compositeFilter.filters) ? filter.compositeFilter.filters : [];
    const each = (item: unknown) => filterMatches(item, doc, databaseName);
    return filter.compositeFilter.op === "OR" ? inner.some(each) : inner.every(each);
  }
  if (isObject(filter.fieldFilter)) return fieldFilterMatches(filter.fieldFilter, doc, databaseName);
  if (isObject(filter.unaryFilter)) return unaryFilterMatches(filter.unaryFilter, doc, databaseName);
  return true;
}

function inScope(target: QueryTarget, path: string): boolean {
  const from = Array.isArray(target.query.from) && isObject(target.query.from[0]) ? target.query.from[0] : {};
  const parent = target.parent === "" ? [] : target.parent.split("/");
  const segments = path.split("/");
  if (!parent.every((segment, index) => segments[index] === segment)) return false;
  if (segments[segments.length - 2] !== from.collectionId) return false;
  if (from.allDescendants === true) return segments.length > parent.length && (segments.length - parent.length) % 2 === 0;
  return segments.length === parent.length + 2;
}

export function matches(target: LiveTarget, doc: LiveDoc, databaseName: string): boolean {
  if ("document" in target) return doc.path === target.document;
  const { query } = target;
  if (!inScope(target, doc.path) || !filterMatches(query.where, doc, databaseName)) return false;
  const explicit = (Array.isArray(query.orderBy) ? query.orderBy : []).filter(isObject);
  for (const order of explicit) {
    if (fieldOf(doc, fieldPathOf(order.field), databaseName) === undefined) return false;
  }
  const orders = ordersOf(query);
  const bound = (name: string) => (isObject(query[name]) ? (query[name] as WireObject) : null);
  const start = bound("startAt");
  if (start && Array.isArray(start.values)) {
    const compared = compareToBound(orders, start.values, doc, databaseName);
    if (start.before === true ? compared < 0 : compared <= 0) return false;
  }
  const end = bound("endAt");
  if (end && Array.isArray(end.values)) {
    const compared = compareToBound(orders, end.values, doc, databaseName);
    if (end.before === true ? compared >= 0 : compared > 0) return false;
  }
  return true;
}

export function comparator(target: LiveTarget, databaseName: string): (left: LiveDoc, right: LiveDoc) => number {
  if ("document" in target) return (left, right) => compareStrings(left.path, right.path);
  const orders = ordersOf(target.query);
  const flip = target.limitToLast ? -1 : 1;
  return (left, right) => flip * compareByOrders(orders, left, right, databaseName);
}

export function arrange<T extends LiveDoc>(target: LiveTarget, docs: T[], databaseName: string): T[] {
  const sorted = [...docs].sort(comparator(target, databaseName));
  if ("document" in target) return sorted;
  const limit = Number(isObject(target.query.limit) ? target.query.limit.value : target.query.limit);
  if (!Number.isInteger(limit) || limit < 0 || sorted.length <= limit) return sorted;
  return target.limitToLast ? sorted.slice(sorted.length - limit) : sorted.slice(0, limit);
}
