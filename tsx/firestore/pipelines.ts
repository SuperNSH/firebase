import {
  AggregateFunction,
  argumentsOf,
  BooleanExpression,
  Constant,
  Expression,
  Field,
  FunctionExpression,
  Ordering,
  subjectOf,
  valueOf,
  Variable,
} from "./expression";
import type { FieldPath } from "./field-path";

function scalar(name: string): (...args: unknown[]) => FunctionExpression {
  return (...args) => new FunctionExpression(name, argumentsOf(args));
}

function boolean(name: string): (...args: unknown[]) => BooleanExpression {
  return (...args) => new BooleanExpression(name, argumentsOf(args));
}

function aggregate(name: string): (...args: unknown[]) => AggregateFunction {
  return (...args) => new AggregateFunction(name, argumentsOf(args));
}

export function field(path: string | FieldPath): Field {
  return new Field(path);
}

export function constant(value: unknown): Constant {
  return new Constant(value);
}

export function variable(name: string): Variable {
  return new Variable(name);
}

export function array(items: unknown[]): FunctionExpression {
  return new FunctionExpression("array", items.map(valueOf));
}

export function map(entries: Record<string, unknown>): FunctionExpression {
  const args = Object.entries(entries).flatMap(([key, value]) => [new Constant(key), valueOf(value)]);
  return new FunctionExpression("map", args);
}

export function documentMatches(query: unknown): BooleanExpression {
  return new BooleanExpression("document_matches", [valueOf(query)]);
}

export function ascending(expression: Expression | string): Ordering {
  return subjectOf(expression).ascending();
}

export function descending(expression: Expression | string): Ordering {
  return subjectOf(expression).descending();
}

export const abs = scalar("abs");
export const add = scalar("add");
export const and = boolean("and");
export const arrayAgg = aggregate("array_agg");
export const arrayAggDistinct = aggregate("array_agg_distinct");
export const arrayConcat = scalar("array_concat");
export const arrayContains = boolean("array_contains");
export const arrayContainsAll = boolean("array_contains_all");
export const arrayContainsAny = boolean("array_contains_any");
export const arrayFilter = scalar("array_filter");
export const arrayFirst = scalar("array_first");
export const arrayFirstN = scalar("array_first_n");
export const arrayGet = scalar("array_get");
export const arrayIndexOf = scalar("array_index_of");
export const arrayIndexOfAll = scalar("array_index_of_all");
export const arrayLast = scalar("array_last");
export const arrayLastIndexOf = scalar("array_last_index_of");
export const arrayLastN = scalar("array_last_n");
export const arrayLength = scalar("array_length");
export const arrayMaximum = scalar("array_maximum");
export const arrayMaximumN = scalar("array_maximum_n");
export const arrayMinimum = scalar("array_minimum");
export const arrayMinimumN = scalar("array_minimum_n");
export const arraySlice = scalar("array_slice");
export const arraySum = scalar("array_sum");
export const arrayTransform = scalar("array_transform");
export const arrayTransformWithIndex = scalar("array_transform_with_index");
export const average = aggregate("average");
export const avg = aggregate("average");
export const byteLength = scalar("byte_length");
export const ceil = scalar("ceil");
export const charLength = scalar("char_length");
export const coalesce = scalar("coalesce");
export const collectionId = scalar("collection_id");
export const concat = scalar("concat");
export const conditional = scalar("conditional");
export const cosineDistance = scalar("cosine_distance");
export const count = aggregate("count");
export const countAll = aggregate("count");
export const countDistinct = aggregate("count_distinct");
export const countIf = aggregate("count_if");
export const currentDocument = scalar("current_document");
export const currentTimestamp = scalar("current_timestamp");
export const divide = scalar("divide");
export const documentId = scalar("document_id");
export const dotProduct = scalar("dot_product");
export const endsWith = boolean("ends_with");
export const eq = boolean("equal");
export const equal = boolean("equal");
export const equalAny = boolean("equal_any");
export const euclideanDistance = scalar("euclidean_distance");
export const exists = boolean("exists");
export const exp = scalar("exp");
export const first = aggregate("first");
export const floor = scalar("floor");
export const geoDistance = scalar("geo_distance");
export const greaterThan = boolean("greater_than");
export const greaterThanOrEqual = boolean("greater_than_or_equal");
export const gt = boolean("greater_than");
export const gte = boolean("greater_than_or_equal");
export const ifAbsent = scalar("if_absent");
export const ifError = scalar("if_error");
export const ifNull = scalar("if_null");
export const isAbsent = boolean("is_absent");
export const isError = boolean("is_error");
export const isType = boolean("is_type");
export const join = scalar("join");
export const last = aggregate("last");
export const length = scalar("length");
export const lessThan = boolean("less_than");
export const lessThanOrEqual = boolean("less_than_or_equal");
export const like = boolean("like");
export const ln = scalar("ln");
export const log = scalar("log");
export const log10 = scalar("log10");
export const logicalMaximum = scalar("logical_maximum");
export const logicalMinimum = scalar("logical_minimum");
export const lt = boolean("less_than");
export const lte = boolean("less_than_or_equal");
export const ltrim = scalar("ltrim");
export const mapEntries = scalar("map_entries");
export const mapGet = scalar("map_get");
export const mapKeys = scalar("map_keys");
export const mapMerge = scalar("map_merge");
export const mapRemove = scalar("map_remove");
export const mapSet = scalar("map_set");
export const mapValues = scalar("map_values");
export const maximum = aggregate("maximum");
export const minimum = aggregate("minimum");
export const mod = scalar("mod");
export const multiply = scalar("multiply");
export const nor = boolean("nor");
export const not = boolean("not");
export const notEqual = boolean("not_equal");
export const notEqualAny = boolean("not_equal_any");
export const or = boolean("or");
export const parent = scalar("parent");
export const pow = scalar("pow");
export const rand = scalar("rand");
export const regexContains = boolean("regex_contains");
export const regexFind = scalar("regex_find");
export const regexFindAll = scalar("regex_find_all");
export const regexMatch = boolean("regex_match");
export const reverse = scalar("reverse");
export const round = scalar("round");
export const rtrim = scalar("rtrim");
export const score = scalar("score");
export const split = scalar("split");
export const sqrt = scalar("sqrt");
export const startsWith = boolean("starts_with");
export const stringConcat = scalar("string_concat");
export const stringContains = boolean("string_contains");
export const stringIndexOf = scalar("string_index_of");
export const stringRepeat = scalar("string_repeat");
export const stringReplaceAll = scalar("string_replace_all");
export const stringReplaceOne = scalar("string_replace_one");
export const stringReverse = scalar("string_reverse");
export const substring = scalar("substring");
export const subtract = scalar("subtract");
export const sum = aggregate("sum");
export const switchOn = scalar("switch_on");
export const timestampAdd = scalar("timestamp_add");
export const timestampDiff = scalar("timestamp_diff");
export const timestampExtract = scalar("timestamp_extract");
export const timestampSubtract = scalar("timestamp_subtract");
export const timestampToUnixMicros = scalar("timestamp_to_unix_micros");
export const timestampToUnixMillis = scalar("timestamp_to_unix_millis");
export const timestampToUnixSeconds = scalar("timestamp_to_unix_seconds");
export const timestampTruncate = scalar("timestamp_truncate");
export const toLower = scalar("to_lower");
export const toUpper = scalar("to_upper");
export const trim = scalar("trim");
export const trunc = scalar("trunc");
export const type = scalar("type");
export const unixMicrosToTimestamp = scalar("unix_micros_to_timestamp");
export const unixMillisToTimestamp = scalar("unix_millis_to_timestamp");
export const unixSecondsToTimestamp = scalar("unix_seconds_to_timestamp");
export const vectorLength = scalar("vector_length");
export const xor = boolean("xor");
