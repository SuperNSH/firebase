import { encodeArgument } from "./codec";
import { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import { invalidArgument, type WireObject } from "./wire";

export type Selectable = string | Field | AliasedExpression;

export function valueOf(input: unknown): Expression {
  if (input instanceof Expression) return input;
  if (Array.isArray(input) && input.some((item) => item instanceof Expression)) {
    return new FunctionExpression("array", input.map(valueOf));
  }
  return new Constant(input);
}

export function subjectOf(input: unknown): Expression {
  return typeof input === "string" || input instanceof FieldPath ? new Field(input) : valueOf(input);
}

export function argumentsOf(inputs: unknown[]): Expression[] {
  return inputs.map((input, index) => (index === 0 ? subjectOf(input) : valueOf(input)));
}

export abstract class Expression {
  abstract readonly expressionType: string;

  abstract toWire(firestore: Firestore | null): WireObject;

  as(alias: string): AliasedExpression {
    return new AliasedExpression(this, alias);
  }

  ascending(): Ordering {
    return new Ordering(this, "ascending");
  }

  descending(): Ordering {
    return new Ordering(this, "descending");
  }

  equal(other: unknown): BooleanExpression {
    return new BooleanExpression("equal", [this, valueOf(other)]);
  }

  notEqual(other: unknown): BooleanExpression {
    return new BooleanExpression("not_equal", [this, valueOf(other)]);
  }

  greaterThan(other: unknown): BooleanExpression {
    return new BooleanExpression("greater_than", [this, valueOf(other)]);
  }

  greaterThanOrEqual(other: unknown): BooleanExpression {
    return new BooleanExpression("greater_than_or_equal", [this, valueOf(other)]);
  }

  lessThan(other: unknown): BooleanExpression {
    return new BooleanExpression("less_than", [this, valueOf(other)]);
  }

  lessThanOrEqual(other: unknown): BooleanExpression {
    return new BooleanExpression("less_than_or_equal", [this, valueOf(other)]);
  }

  equalAny(values: unknown): BooleanExpression {
    return new BooleanExpression("equal_any", [this, valueOf(values)]);
  }

  notEqualAny(values: unknown): BooleanExpression {
    return new BooleanExpression("not_equal_any", [this, valueOf(values)]);
  }

  arrayContains(value: unknown): BooleanExpression {
    return new BooleanExpression("array_contains", [this, valueOf(value)]);
  }

  exists(): BooleanExpression {
    return new BooleanExpression("exists", [this]);
  }

  isAbsent(): BooleanExpression {
    return new BooleanExpression("is_absent", [this]);
  }

  subtract(other: unknown): FunctionExpression {
    return new FunctionExpression("subtract", [this, valueOf(other)]);
  }

  multiply(other: unknown): FunctionExpression {
    return new FunctionExpression("multiply", [this, valueOf(other)]);
  }

  divide(other: unknown): FunctionExpression {
    return new FunctionExpression("divide", [this, valueOf(other)]);
  }

  sum(): AggregateFunction {
    return new AggregateFunction("sum", [this]);
  }

  average(): AggregateFunction {
    return new AggregateFunction("average", [this]);
  }

  count(): AggregateFunction {
    return new AggregateFunction("count", [this]);
  }

  minimum(): AggregateFunction {
    return new AggregateFunction("minimum", [this]);
  }

  maximum(): AggregateFunction {
    return new AggregateFunction("maximum", [this]);
  }
}

export class Field extends Expression {
  readonly expressionType = "Field";
  readonly fieldName: string;

  constructor(path: string | FieldPath) {
    super();
    this.fieldName = FieldPath.of(path).toString();
  }

  toWire(): WireObject {
    return { fieldReferenceValue: this.fieldName };
  }
}

export class Constant extends Expression {
  readonly expressionType = "Constant";

  constructor(readonly value: unknown) {
    super();
  }

  toWire(firestore: Firestore | null): WireObject {
    return encodeArgument(this.value, firestore);
  }
}

export class WireConstant extends Expression {
  readonly expressionType = "Constant";

  constructor(readonly wire: WireObject) {
    super();
  }

  toWire(): WireObject {
    return this.wire;
  }
}

export class Variable extends Expression {
  readonly expressionType = "Variable";

  constructor(readonly name: string) {
    super();
    if (!name) throw invalidArgument("a pipeline variable needs a name");
  }

  toWire(): WireObject {
    return { variableReferenceValue: this.name };
  }
}

export class FunctionExpression extends Expression {
  readonly expressionType: string = "Function";

  constructor(
    readonly name: string,
    readonly params: Expression[],
  ) {
    super();
  }

  toWire(firestore: Firestore | null): WireObject {
    return { functionValue: { name: this.name, args: this.params.map((param) => param.toWire(firestore)) } };
  }
}

export class BooleanExpression extends FunctionExpression {
  override readonly expressionType = "BooleanExpression";

  and(other: BooleanExpression): BooleanExpression {
    return new BooleanExpression("and", [this, other]);
  }

  or(other: BooleanExpression): BooleanExpression {
    return new BooleanExpression("or", [this, other]);
  }

  countIf(): AggregateFunction {
    return new AggregateFunction("count_if", [this]);
  }
}

export class AggregateFunction {
  readonly expressionType = "AggregateFunction";

  constructor(
    readonly name: string,
    readonly params: Expression[],
  ) {}

  as(alias: string): AliasedAggregate {
    return new AliasedAggregate(this, alias);
  }

  toWire(firestore: Firestore | null): WireObject {
    return { functionValue: { name: this.name, args: this.params.map((param) => param.toWire(firestore)) } };
  }
}

export class AliasedExpression {
  constructor(
    readonly expr: Expression,
    readonly alias: string,
  ) {
    if (!alias) throw invalidArgument("an alias is not empty");
  }
}

export class AliasedAggregate {
  constructor(
    readonly aggregate: AggregateFunction,
    readonly alias: string,
  ) {
    if (!alias) throw invalidArgument("an alias is not empty");
  }
}

export class Ordering {
  constructor(
    readonly expr: Expression,
    readonly direction: "ascending" | "descending",
  ) {}

  toWire(firestore: Firestore | null): WireObject {
    return {
      mapValue: { fields: { direction: { stringValue: this.direction }, expression: this.expr.toWire(firestore) } },
    };
  }
}

export function selectable(input: Selectable): AliasedExpression {
  if (input instanceof AliasedExpression) return input;
  const field = typeof input === "string" ? new Field(input) : input;
  if (!(field instanceof Field)) throw invalidArgument("a selection is a field name, a Field or an aliased expression");
  return new AliasedExpression(field, field.fieldName);
}

export function aliasedMap(
  entries: (AliasedExpression | AliasedAggregate)[],
  firestore: Firestore | null,
): WireObject {
  const fields: WireObject = {};
  for (const entry of entries) {
    if (Object.hasOwn(fields, entry.alias)) throw invalidArgument(`the alias \`${entry.alias}\` is used twice`);
    fields[entry.alias] = entry instanceof AliasedExpression ? entry.expr.toWire(firestore) : entry.aggregate.toWire(firestore);
  }
  return { mapValue: { fields } };
}
