import type { FieldPath } from "./field-path";
import type { Query } from "./reference";
import type { DocumentData, OrderByDirection, QueryConstraintType, WhereFilterOp } from "./types";

type AnyQuery = Query<any, any>;

export abstract class QueryConstraint {
  abstract readonly type: QueryConstraintType;
  abstract apply(query: AnyQuery): AnyQuery;
}

export type QueryFilterConstraint = QueryFieldFilterConstraint | QueryCompositeFilterConstraint;

export class QueryFieldFilterConstraint extends QueryConstraint {
  readonly type = "where";

  constructor(
    readonly field: string | FieldPath,
    readonly op: WhereFilterOp,
    readonly value: unknown,
  ) {
    super();
  }

  apply(query: AnyQuery): AnyQuery {
    return query.where(this);
  }
}

export class QueryCompositeFilterConstraint {
  constructor(
    readonly type: "or" | "and",
    readonly constraints: QueryFilterConstraint[],
  ) {}

  apply(query: AnyQuery): AnyQuery {
    return query.where(this);
  }
}

export class QueryOrderByConstraint extends QueryConstraint {
  readonly type = "orderBy";

  constructor(
    private readonly field: string | FieldPath,
    private readonly direction?: OrderByDirection,
  ) {
    super();
  }

  apply(query: AnyQuery): AnyQuery {
    return query.orderBy(this.field, this.direction);
  }
}

export class QueryLimitConstraint extends QueryConstraint {
  constructor(
    readonly type: "limit" | "limitToLast",
    private readonly count: number,
  ) {
    super();
  }

  apply(query: AnyQuery): AnyQuery {
    return query[this.type](this.count);
  }
}

export class QueryStartAtConstraint extends QueryConstraint {
  constructor(
    readonly type: "startAt" | "startAfter",
    private readonly cursor: unknown[],
  ) {
    super();
  }

  apply(query: AnyQuery): AnyQuery {
    return query[this.type](...this.cursor);
  }
}

export class QueryEndAtConstraint extends QueryConstraint {
  constructor(
    readonly type: "endAt" | "endBefore",
    private readonly cursor: unknown[],
  ) {
    super();
  }

  apply(query: AnyQuery): AnyQuery {
    return query[this.type](...this.cursor);
  }
}

export type QueryNonFilterConstraint =
  | QueryOrderByConstraint
  | QueryLimitConstraint
  | QueryStartAtConstraint
  | QueryEndAtConstraint;

export function query<AppModelType, DbModelType extends DocumentData>(
  source: Query<AppModelType, DbModelType>,
  ...constraints: (QueryConstraint | QueryCompositeFilterConstraint)[]
): Query<AppModelType, DbModelType> {
  return constraints.reduce<AnyQuery>((built, constraint) => constraint.apply(built), source);
}

export function where(field: string | FieldPath, op: WhereFilterOp, value: unknown): QueryFieldFilterConstraint {
  return new QueryFieldFilterConstraint(field, op, value);
}

export function and(...constraints: QueryFilterConstraint[]): QueryCompositeFilterConstraint {
  return new QueryCompositeFilterConstraint("and", constraints);
}

export function or(...constraints: QueryFilterConstraint[]): QueryCompositeFilterConstraint {
  return new QueryCompositeFilterConstraint("or", constraints);
}

export const Filter = Object.assign((...args: Parameters<typeof where>) => where(...args), { and, or });

export function orderBy(field: string | FieldPath, direction?: OrderByDirection): QueryOrderByConstraint {
  return new QueryOrderByConstraint(field, direction);
}

export function limit(count: number): QueryLimitConstraint {
  return new QueryLimitConstraint("limit", count);
}

export function limitToLast(count: number): QueryLimitConstraint {
  return new QueryLimitConstraint("limitToLast", count);
}

export function startAt(...cursor: unknown[]): QueryStartAtConstraint {
  return new QueryStartAtConstraint("startAt", cursor);
}

export function startAfter(...cursor: unknown[]): QueryStartAtConstraint {
  return new QueryStartAtConstraint("startAfter", cursor);
}

export function endAt(...cursor: unknown[]): QueryEndAtConstraint {
  return new QueryEndAtConstraint("endAt", cursor);
}

export function endBefore(...cursor: unknown[]): QueryEndAtConstraint {
  return new QueryEndAtConstraint("endBefore", cursor);
}
