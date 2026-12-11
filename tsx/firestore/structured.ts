import { FieldPath } from "./field-path";
import { splitServerPath } from "./matcher";
import type { WhereFilterOp } from "./types";
import { invalidArgument, isObject, type WireObject } from "./wire";

export interface FieldFilter {
  field: FieldPath;
  op: WhereFilterOp;
  value: WireObject;
}

export type QueryFilter = FieldFilter | { composite: "AND" | "OR"; filters: QueryFilter[] };

export interface Order {
  field: FieldPath;
  descending: boolean;
}

export interface Bound {
  values: WireObject[];
  inclusive: boolean;
}

export interface QueryState {
  parent: string[];
  collectionId: string;
  allDescendants: boolean;
  filters: QueryFilter[];
  orders: Order[];
  limit: number | null;
  limitToLast: boolean;
  startAt: Bound | null;
  endAt: Bound | null;
}

const WIRE_OPS: Record<WhereFilterOp, string> = {
  "==": "EQUAL",
  "<": "LESS_THAN",
  "<=": "LESS_THAN_OR_EQUAL",
  ">": "GREATER_THAN",
  ">=": "GREATER_THAN_OR_EQUAL",
  "!=": "NOT_EQUAL",
  "array-contains": "ARRAY_CONTAINS",
  in: "IN",
  "not-in": "NOT_IN",
  "array-contains-any": "ARRAY_CONTAINS_ANY",
};

const INEQUALITIES: WhereFilterOp[] = ["<", "<=", ">", ">=", "!=", "not-in"];

const CONFLICTS: Partial<Record<WhereFilterOp, WhereFilterOp[]>> = {
  "!=": ["!=", "not-in"],
  "array-contains-any": ["not-in"],
  in: ["not-in"],
  "not-in": ["array-contains-any", "in", "not-in", "!="],
};

export function collectionState(path: string[]): QueryState {
  return {
    parent: path.slice(0, -1),
    collectionId: path[path.length - 1]!,
    allDescendants: false,
    filters: [],
    orders: [],
    limit: null,
    limitToLast: false,
    startAt: null,
    endAt: null,
  };
}

export function assertOp(op: string): asserts op is WhereFilterOp {
  if (!Object.hasOwn(WIRE_OPS, op)) {
    throw invalidArgument(`${op} is not a where op; one of ${Object.keys(WIRE_OPS).join(", ")}`);
  }
}

export function takesList(op: WhereFilterOp): boolean {
  return op === "in" || op === "not-in" || op === "array-contains-any";
}

function fieldFilters(filters: QueryFilter[]): FieldFilter[] {
  return filters.flatMap((filter) => ("composite" in filter ? fieldFilters(filter.filters) : [filter]));
}

export function assertNoConflict(known: QueryFilter[], added: QueryFilter): void {
  const ops = fieldFilters(known).map((filter) => filter.op);
  for (const { op } of fieldFilters([added])) {
    const clash = CONFLICTS[op]?.find((other) => ops.includes(other));
    if (clash) throw invalidArgument(`a query cannot use \`${op}\` and \`${clash}\` together`);
    ops.push(op);
  }
}

function wireFilter(filter: QueryFilter): WireObject {
  if ("composite" in filter) {
    const filters = filter.filters.map(wireFilter);
    return filters.length === 1 ? filters[0]! : { compositeFilter: { op: filter.composite, filters } };
  }
  const field = { fieldPath: filter.field.toString() };
  const unary = unaryOp(filter);
  if (unary) return { unaryFilter: { field, op: unary } };
  return { fieldFilter: { field, op: WIRE_OPS[filter.op], value: filter.value } };
}

function unaryOp({ op, value }: FieldFilter): string | null {
  if (op !== "==" && op !== "!=") return null;
  const subject = "nullValue" in value ? "NULL" : value.doubleValue === "NaN" ? "NAN" : null;
  if (!subject) return null;
  return op === "==" ? `IS_${subject}` : `IS_NOT_${subject}`;
}

export function normalizedOrders(state: QueryState, documentId: FieldPath): Order[] {
  const orders = [...state.orders];
  const descending = orders[orders.length - 1]?.descending ?? false;
  const has = (field: FieldPath) => orders.some((order) => order.field.isEqual(field));
  const unequal = fieldFilters(state.filters)
    .filter(({ op, field }) => INEQUALITIES.includes(op) && !field.isDocumentId)
    .map(({ field }) => field)
    .sort((a, b) => (a.toString() < b.toString() ? -1 : 1));
  for (const field of unequal) {
    if (!has(field)) orders.push({ field, descending });
  }
  if (!has(documentId)) orders.push({ field: documentId, descending });
  return orders;
}

export function structuredQuery(state: QueryState): WireObject {
  const { filters, limitToLast } = state;
  if (limitToLast && state.orders.length === 0) {
    throw invalidArgument("limitToLast needs at least one orderBy");
  }
  const [start, end] = limitToLast ? [state.endAt, state.startAt] : [state.startAt, state.endAt];
  const from = { collectionId: state.collectionId, ...(state.allDescendants ? { allDescendants: true } : {}) };
  const orderBy = state.orders.map(({ field, descending }) => ({
    field: { fieldPath: field.toString() },
    direction: descending === limitToLast ? "ASCENDING" : "DESCENDING",
  }));
  return {
    from: [from],
    ...(filters.length > 0 ? { where: wireFilter({ composite: "AND", filters }) } : {}),
    ...(orderBy.length > 0 ? { orderBy } : {}),
    ...(start ? { startAt: { values: start.values, before: start.inclusive } } : {}),
    ...(end ? { endAt: { values: end.values, before: !end.inclusive } } : {}),
    ...(state.limit === null ? {} : { limit: state.limit }),
  };
}

const OPS_BY_WIRE = Object.fromEntries(Object.entries(WIRE_OPS).map(([op, wire]) => [wire, op as WhereFilterOp]));

const UNARY_FILTERS: Record<string, [WhereFilterOp, WireObject]> = {
  IS_NULL: ["==", { nullValue: null }],
  IS_NAN: ["==", { doubleValue: "NaN" }],
  IS_NOT_NULL: ["!=", { nullValue: null }],
  IS_NOT_NAN: ["!=", { doubleValue: "NaN" }],
};

function fieldFromWire(reference: unknown): FieldPath {
  if (!isObject(reference) || typeof reference.fieldPath !== "string" || reference.fieldPath === "") {
    throw invalidArgument("the saved query names a field without a path");
  }
  return new FieldPath(...splitServerPath(reference.fieldPath));
}

function filterFromWire(filter: unknown): QueryFilter {
  if (isObject(filter) && isObject(filter.compositeFilter)) {
    const { op, filters } = filter.compositeFilter;
    return { composite: op === "OR" ? "OR" : "AND", filters: (Array.isArray(filters) ? filters : []).map(filterFromWire) };
  }
  if (isObject(filter) && isObject(filter.fieldFilter)) {
    const op = OPS_BY_WIRE[String(filter.fieldFilter.op)];
    const { value } = filter.fieldFilter;
    if (op === undefined || !isObject(value)) throw invalidArgument("the saved query has a filter this client does not know");
    return { field: fieldFromWire(filter.fieldFilter.field), op, value };
  }
  if (isObject(filter) && isObject(filter.unaryFilter)) {
    const unary = UNARY_FILTERS[String(filter.unaryFilter.op)];
    if (unary === undefined) throw invalidArgument("the saved query has a filter this client does not know");
    return { field: fieldFromWire(filter.unaryFilter.field), op: unary[0], value: unary[1] };
  }
  throw invalidArgument("the saved query has a filter this client does not know");
}

function boundFromWire(bound: unknown, start: boolean): Bound | null {
  if (!isObject(bound) || !Array.isArray(bound.values)) return null;
  const before = bound.before === true;
  return { values: bound.values.filter(isObject), inclusive: start ? before : !before };
}

export function stateFromWire(parent: string[], query: WireObject, limitToLast: boolean): QueryState {
  const [from] = Array.isArray(query.from) ? query.from : [];
  if (!isObject(from) || typeof from.collectionId !== "string" || from.collectionId === "") {
    throw invalidArgument("the saved query has no collection");
  }
  const where = query.where === undefined ? null : filterFromWire(query.where);
  const filters = where === null ? [] : "composite" in where && where.composite === "AND" ? where.filters : [where];
  const orders = (Array.isArray(query.orderBy) ? query.orderBy : []).filter(isObject).map((order) => ({
    field: fieldFromWire(order.field),
    descending: order.direction === "DESCENDING",
  }));
  const rawLimit = isObject(query.limit) ? query.limit.value : query.limit;
  const limit = rawLimit === undefined ? null : Number(rawLimit);
  if (limit !== null && (!Number.isInteger(limit) || limit < 1)) throw invalidArgument("the saved query has a bad limit");
  return {
    parent,
    collectionId: from.collectionId,
    allDescendants: from.allDescendants === true,
    filters,
    orders,
    limit,
    limitToLast: limitToLast && limit !== null,
    startAt: boundFromWire(query.startAt, true),
    endAt: boundFromWire(query.endAt, false),
  };
}
