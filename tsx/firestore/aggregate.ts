import { decodeValue } from "./codec";
import { FieldPath } from "./field-path";
import type { Query } from "./reference";
import type { AggregateSpec, AggregateSpecData, AggregateType, DocumentData } from "./types";
import { invalidArgument, invalidResponse, isObject, type WireObject } from "./wire";

export class AggregateField<T = unknown> {
  readonly type = "AggregateField";
  declare readonly valueType?: T;

  constructor(
    readonly aggregateType: AggregateType = "count",
    readonly fieldPath?: FieldPath,
  ) {}

  toWire(): WireObject {
    if (!this.fieldPath) return { [this.aggregateType]: {} };
    return { [this.aggregateType]: { field: { fieldPath: this.fieldPath.toString() } } };
  }
}

export class AggregateQuerySnapshot<
  Spec extends AggregateSpec = AggregateSpec,
  AppModelType = DocumentData,
  DbModelType extends DocumentData = DocumentData,
> {
  readonly type = "AggregateQuerySnapshot";

  constructor(
    readonly query: Query<AppModelType, DbModelType>,
    private readonly values: AggregateSpecData<Spec>,
  ) {}

  data(): AggregateSpecData<Spec> {
    return { ...this.values };
  }
}

export class AggregateQuery<
  Spec extends AggregateSpec = AggregateSpec,
  AppModelType = DocumentData,
  DbModelType extends DocumentData = DocumentData,
> {
  constructor(
    readonly query: Query<AppModelType, DbModelType>,
    private readonly spec: Spec,
  ) {}

  async get(): Promise<AggregateQuerySnapshot<Spec, AppModelType, DbModelType>> {
    const fields = Object.entries(this.spec);
    if (fields.length === 0 || fields.some(([, field]) => !(field instanceof AggregateField))) {
      throw invalidArgument("an aggregate needs at least one count(), sum() or average()");
    }
    const { firestore, state } = this.query;
    const aggregations = fields.map(([, field], index) => ({ alias: `a${index}`, ...field.toWire() }));
    const result = await firestore.runAggregation(state.parent, {
      structuredQuery: this.query.structured(),
      aggregations,
    });
    const values = fields.map(([alias], index) => {
      const value = result[`a${index}`];
      if (!isObject(value)) throw invalidResponse("the aggregation answered without one of its fields");
      return [alias, decodeValue(value)];
    });
    return new AggregateQuerySnapshot(this.query, Object.fromEntries(values) as AggregateSpecData<Spec>);
  }
}

export function count(): AggregateField<number> {
  return new AggregateField<number>("count");
}

export function sum(field: string | FieldPath): AggregateField<number> {
  return new AggregateField<number>("sum", FieldPath.of(field));
}

export function average(field: string | FieldPath): AggregateField<number | null> {
  return new AggregateField<number | null>("avg", FieldPath.of(field));
}

export function aggregateFieldEqual(left: AggregateField<unknown>, right: AggregateField<unknown>): boolean {
  return (
    left instanceof AggregateField &&
    right instanceof AggregateField &&
    JSON.stringify(left.toWire()) === JSON.stringify(right.toWire())
  );
}

export function aggregateQuerySnapshotEqual<Spec extends AggregateSpec>(
  left: AggregateQuerySnapshot<Spec, any, any>,
  right: AggregateQuerySnapshot<Spec, any, any>,
): boolean {
  if (!(left instanceof AggregateQuerySnapshot) || !(right instanceof AggregateQuerySnapshot)) return false;
  const [known, other] = [Object.entries(left.data()), new Map<string, unknown>(Object.entries(right.data()))];
  return (
    left.query.isEqual(right.query) &&
    known.length === other.size &&
    known.every(([alias, value]) => other.has(alias) && Object.is(other.get(alias), value))
  );
}
