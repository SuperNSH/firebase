import { decodeFields, decodeValue } from "./codec";
import {
  AggregateFunction,
  AliasedAggregate,
  AliasedExpression,
  aliasedMap,
  BooleanExpression,
  Expression,
  Field,
  Ordering,
  selectable,
  valueOf,
  WireConstant,
  type Selectable,
} from "./expression";
import { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import { DocumentReference, type Query } from "./reference";
import { normalizedOrders, type QueryFilter, type QueryState } from "./structured";
import type { DocumentData } from "./types";
import { Timestamp } from "./values";
import { invalidArgument, invalidResponse, isObject, pathFromName, splitCollectionPath, splitDocPath, type WireObject } from "./wire";

type Argument = Expression | Ordering | WireObject | ((firestore: Firestore) => WireObject);

interface Stage {
  name: string;
  args: Argument[];
  options: Record<string, Argument>;
}

export interface FindNearestOptions {
  field: string | Field;
  vectorValue: unknown;
  distanceMeasure: "euclidean" | "cosine" | "dot_product";
  limit?: number;
  distanceField?: string;
}

export interface SampleOptions {
  documents?: number;
  percentage?: number;
}

export interface SearchOptions {
  query: string | BooleanExpression;
}

export interface AggregateOptions {
  accumulators: AliasedAggregate[];
  groups?: Selectable[];
}

export interface PipelineExecuteOptions {
  pipeline: Pipeline;
  indexMode?: "recommended";
}

function encodeStageArgument(argument: Argument, firestore: Firestore): WireObject {
  if (argument instanceof Expression || argument instanceof Ordering) return argument.toWire(firestore);
  return typeof argument === "function" ? argument(firestore) : argument;
}

function wholeNumber(value: number, what: string): WireObject {
  if (!Number.isSafeInteger(value) || value < 0) throw invalidArgument(`${what} is a whole number of at least 0`);
  return { integerValue: `${value}` };
}

function fieldOf(input: string | Field): Field {
  return typeof input === "string" ? new Field(input) : input;
}

function stage(name: string, args: Argument[] = [], options: Record<string, Argument> = {}): Stage {
  return { name, args, options };
}

export class Pipeline {
  constructor(
    readonly firestore: Firestore,
    private readonly stages: readonly Stage[],
  ) {}

  where(condition: BooleanExpression): Pipeline {
    return this.with(stage("where", [condition]));
  }

  select(...selections: Selectable[]): Pipeline {
    const aliased = selections.map(selectable);
    return this.with(stage("select", [(firestore) => aliasedMap(aliased, firestore)]));
  }

  addFields(...fields: AliasedExpression[]): Pipeline {
    return this.with(stage("add_fields", [(firestore) => aliasedMap(fields, firestore)]));
  }

  removeFields(...fields: (string | Field)[]): Pipeline {
    return this.with(stage("remove_fields", fields.map(fieldOf)));
  }

  sort(...orderings: Ordering[]): Pipeline {
    if (orderings.length === 0) throw invalidArgument("sort needs at least one ordering");
    return this.with(stage("sort", orderings));
  }

  limit(limit: number): Pipeline {
    return this.with(stage("limit", [wholeNumber(limit, "limit")]));
  }

  offset(offset: number): Pipeline {
    return this.with(stage("offset", [wholeNumber(offset, "offset")]));
  }

  aggregate(...accumulators: AliasedAggregate[]): Pipeline;
  aggregate(options: AggregateOptions): Pipeline;
  aggregate(...input: (AliasedAggregate | AggregateOptions)[]): Pipeline {
    const [first] = input;
    const options: AggregateOptions =
      first instanceof AliasedAggregate || first === undefined ? { accumulators: input as AliasedAggregate[] } : first;
    const groups = (options.groups ?? []).map(selectable);
    return this.with(
      stage("aggregate", [
        (firestore) => aliasedMap(options.accumulators, firestore),
        (firestore) => aliasedMap(groups, firestore),
      ]),
    );
  }

  distinct(...groups: Selectable[]): Pipeline {
    const aliased = groups.map(selectable);
    return this.with(stage("distinct", [(firestore) => aliasedMap(aliased, firestore)]));
  }

  findNearest(options: FindNearestOptions): Pipeline {
    const extra: Record<string, Argument> = {};
    if (options.limit !== undefined) extra.limit = wholeNumber(options.limit, "limit");
    if (options.distanceField !== undefined) extra.distance_field = new Field(options.distanceField);
    const measure = { stringValue: options.distanceMeasure };
    return this.with(stage("find_nearest", [fieldOf(options.field), valueOf(options.vectorValue), measure], extra));
  }

  search(options: SearchOptions): Pipeline {
    const query = typeof options.query === "string" ? { stringValue: options.query } : options.query;
    return this.with(stage("search", [], { query }));
  }

  define(...variables: AliasedExpression[]): Pipeline {
    return this.with(stage("define", [(firestore) => aliasedMap(variables, firestore)]));
  }

  replaceWith(value: string | Expression): Pipeline {
    const expression = typeof value === "string" ? new Field(value) : value;
    return this.with(stage("replace_with", [expression, { stringValue: "full_replace" }]));
  }

  sample(documents: number): Pipeline;
  sample(options: SampleOptions): Pipeline;
  sample(input: number | SampleOptions): Pipeline {
    const options: SampleOptions = typeof input === "number" ? { documents: input } : input;
    if (options.percentage !== undefined) {
      if (!(options.percentage >= 0 && options.percentage <= 1)) throw invalidArgument("a sample percentage is from 0 to 1");
      return this.with(stage("sample", [{ doubleValue: options.percentage }, { stringValue: "percent" }]));
    }
    return this.with(stage("sample", [wholeNumber(options.documents ?? -1, "a sample size"), { stringValue: "documents" }]));
  }

  union(other: Pipeline): Pipeline {
    if (other.firestore !== this.firestore) throw invalidArgument("a union joins pipelines of one Firestore");
    return this.with(stage("union", [(firestore) => ({ pipelineValue: other.wire(firestore) })]));
  }

  unnest(input: Selectable, indexField?: string): Pipeline {
    const aliased = selectable(input);
    const options: Record<string, Argument> = indexField === undefined ? {} : { index_field: new Field(indexField) };
    return this.with(stage("unnest", [aliased.expr, new Field(aliased.alias)], options));
  }

  rawStage(name: string, params: unknown[] = [], options: Record<string, unknown> = {}): Pipeline {
    if (!name) throw invalidArgument("a raw stage needs a name");
    const encodedOptions = Object.fromEntries(Object.entries(options).map(([key, value]) => [key, valueOf(value)]));
    return this.with(stage(name, params.map(rawArgument), encodedOptions));
  }

  toRequest(options: Omit<PipelineExecuteOptions, "pipeline"> = {}): WireObject {
    const structuredPipeline: WireObject = { pipeline: this.wire(this.firestore) };
    if (options.indexMode !== undefined) {
      structuredPipeline.options = { index_mode: { stringValue: options.indexMode } };
    }
    return { structuredPipeline };
  }

  async execute(options: Omit<PipelineExecuteOptions, "pipeline"> = {}): Promise<PipelineSnapshot> {
    const items = await this.firestore.executePipeline(this.toRequest(options));
    return PipelineSnapshot.fromResponse(this, items);
  }

  private wire(firestore: Firestore): WireObject {
    return {
      stages: this.stages.map(({ name, args, options }) => {
        const encoded: WireObject = { name, args: args.map((argument) => encodeStageArgument(argument, firestore)) };
        const entries = Object.entries(options);
        if (entries.length > 0) {
          encoded.options = Object.fromEntries(entries.map(([key, value]) => [key, encodeStageArgument(value, firestore)]));
        }
        return encoded;
      }),
    };
  }

  private with(next: Stage): Pipeline {
    return new Pipeline(this.firestore, [...this.stages, next]);
  }
}

function rawArgument(param: unknown): Argument {
  if (param instanceof AliasedExpression) return (firestore) => aliasedMap([param], firestore);
  if (param instanceof AliasedAggregate) return (firestore) => aliasedMap([param], firestore);
  if (param instanceof AggregateFunction) return (firestore) => param.toWire(firestore);
  if (param instanceof Ordering) return param;
  return valueOf(param);
}

const WHERE_FUNCTIONS: Record<string, string> = {
  "==": "equal",
  "!=": "not_equal",
  "<": "less_than",
  "<=": "less_than_or_equal",
  ">": "greater_than",
  ">=": "greater_than_or_equal",
  "array-contains": "array_contains",
  in: "equal_any",
  "not-in": "not_equal_any",
  "array-contains-any": "array_contains_any",
};

function conditionOf(filter: QueryFilter): BooleanExpression {
  if ("composite" in filter) {
    const inner = filter.filters.map(conditionOf);
    if (inner.length === 1) return inner[0]!;
    return new BooleanExpression(filter.composite === "OR" ? "or" : "and", inner);
  }
  return new BooleanExpression(WHERE_FUNCTIONS[filter.op]!, [new Field(filter.field), new WireConstant(filter.value)]);
}

export class PipelineSource {
  constructor(readonly firestore: Firestore) {}

  collection(path: string | { path: string }): Pipeline {
    const segments = splitCollectionPath(typeof path === "string" ? path : path.path);
    return this.start(stage("collection", [{ referenceValue: `/${segments.join("/")}` }]));
  }

  collectionGroup(collectionId: string): Pipeline {
    if (!collectionId || collectionId.includes("/")) {
      throw invalidArgument("a collection group is named by one collection id, without a slash");
    }
    return this.start(stage("collection_group", [{ referenceValue: "" }, { stringValue: collectionId }]));
  }

  database(): Pipeline {
    return this.start(stage("database"));
  }

  documents(documents: (string | DocumentReference<any, any>)[]): Pipeline {
    if (documents.length === 0) throw invalidArgument("a documents source needs at least one document");
    const references = documents.map((document) => {
      if (document instanceof DocumentReference) {
        if (document.firestore !== this.firestore) throw invalidArgument("the document is in another Firestore");
        return { referenceValue: `/${document.path}` };
      }
      return { referenceValue: `/${splitDocPath(document).join("/")}` };
    });
    return this.start(stage("documents", references));
  }

  createFrom(query: Query<any, any>): Pipeline {
    if (query.firestore !== this.firestore) throw invalidArgument("the query is in another Firestore");
    const state: QueryState = query.state;
    if (state.startAt || state.endAt) throw invalidArgument("a pipeline cannot start from a query with cursors");
    let pipeline = state.allDescendants
      ? this.collectionGroup(state.collectionId)
      : this.collection([...state.parent, state.collectionId].join("/"));
    const conditions = state.filters.map(conditionOf);
    for (const { field } of state.orders) {
      if (!field.isDocumentId) conditions.push(new Field(field).exists());
    }
    if (conditions.length === 1) pipeline = pipeline.where(conditions[0]!);
    if (conditions.length > 1) pipeline = pipeline.where(new BooleanExpression("and", conditions));
    const orders = normalizedOrders(state, FieldPath.documentId());
    const sorted = (flip: boolean) =>
      orders.map(({ field, descending }) => (descending !== flip ? new Field(field).descending() : new Field(field).ascending()));
    if (state.limit === null) return pipeline.sort(...sorted(false));
    if (!state.limitToLast) return pipeline.sort(...sorted(false)).limit(state.limit);
    return pipeline.sort(...sorted(true)).limit(state.limit).sort(...sorted(false));
  }

  private start(first: Stage): Pipeline {
    this.firestore.assertRunning();
    return new Pipeline(this.firestore, [first]);
  }
}

export class PipelineResult<AppModelType = DocumentData> {
  constructor(
    private readonly firestore: Firestore,
    readonly ref: DocumentReference | undefined,
    private readonly fields: WireObject,
    readonly createTime: Timestamp | undefined,
    readonly updateTime: Timestamp | undefined,
  ) {}

  get id(): string | undefined {
    return this.ref?.id;
  }

  data(): AppModelType {
    return decodeFields(this.fields, this.firestore) as AppModelType;
  }

  get(field: string | FieldPath): any {
    let current: unknown = this.fields;
    let found: unknown;
    for (const segment of FieldPath.of(field).segments) {
      if (!isObject(current) || !Object.hasOwn(current, segment)) return undefined;
      found = current[segment];
      current = isObject(found) && isObject(found.mapValue) ? (found.mapValue.fields ?? {}) : undefined;
    }
    return decodeValue(found, this.firestore);
  }

  isEqual(other: PipelineResult<any>): boolean {
    return (
      other instanceof PipelineResult &&
      (this.ref?.path ?? null) === (other.ref?.path ?? null) &&
      JSON.stringify(sorted(this.fields)) === JSON.stringify(sorted(other.fields))
    );
  }
}

function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted);
  if (!isObject(value)) return value;
  return Object.fromEntries(
    Object.keys(value)
      .sort()
      .map((key) => [key, sorted(value[key])]),
  );
}

function time(value: unknown): Timestamp | undefined {
  return typeof value === "string" ? Timestamp.fromWire(value) : undefined;
}

export class PipelineSnapshot {
  constructor(
    readonly pipeline: Pipeline,
    readonly results: PipelineResult[],
    readonly executionTime: Timestamp | undefined,
  ) {}

  static fromResponse(pipeline: Pipeline, items: unknown[]): PipelineSnapshot {
    const { firestore } = pipeline;
    const results: PipelineResult[] = [];
    let executionTime: Timestamp | undefined;
    for (const item of items) {
      if (!isObject(item)) continue;
      executionTime = time(item.executionTime) ?? executionTime;
      if (item.results === undefined) continue;
      if (!Array.isArray(item.results)) throw invalidResponse("the pipeline answered with results that are not a list");
      for (const result of item.results) {
        if (!isObject(result)) throw invalidResponse("a pipeline result is not an object");
        if (result.fields !== undefined && !isObject(result.fields)) {
          throw invalidResponse("a pipeline result has fields that are not an object");
        }
        const ref = typeof result.name === "string" ? new DocumentReference(firestore, pathFromName(result.name)) : undefined;
        const fields = isObject(result.fields) ? result.fields : {};
        results.push(new PipelineResult(firestore, ref, fields, time(result.createTime), time(result.updateTime)));
      }
    }
    return new PipelineSnapshot(pipeline, results, executionTime);
  }
}

export function pipelineResultEqual(left: PipelineResult<any>, right: PipelineResult<any>): boolean {
  return left.isEqual(right);
}

export function execute(input: Pipeline | PipelineExecuteOptions): Promise<PipelineSnapshot> {
  if (input instanceof Pipeline) return input.execute();
  const { pipeline, ...options } = input;
  return pipeline.execute(options);
}

