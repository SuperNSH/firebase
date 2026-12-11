import type { AggregateField } from "./aggregate";
import type { FieldPath } from "./field-path";
import type { FieldValue } from "./field-value";
import type { QueryDocumentSnapshot } from "./snapshot";

export type Primitive = string | number | boolean | undefined | null;

export interface DocumentData {
  [key: string]: any;
}

export type PartialWithFieldValue<T> =
  | Partial<T>
  | (T extends Primitive
      ? T
      : T extends {}
        ? { [K in keyof T]?: PartialWithFieldValue<T[K]> | FieldValue }
        : never);

export type UnionToIntersection<U> = (U extends unknown ? (k: U) => void : never) extends (
  k: infer I,
) => void
  ? I
  : never;

export type ChildTypes<T> =
  T extends Record<string, unknown>
    ? { [K in keyof T & string]: ChildTypes<T[K]> }[keyof T & string] | T
    : T;

export type AddPrefixToKeys<Prefix extends string, T extends Record<string, unknown>> = {
  [K in keyof T & string as `${Prefix}.${K}`]+?: string extends K
    ? PartialWithFieldValue<ChildTypes<T[K]>> | FieldValue
    : T[K];
};

export type ChildUpdateFields<K extends string, V> =
  V extends Record<string, unknown> ? AddPrefixToKeys<K, UpdateData<V>> : never;

export type NestedUpdateFields<T extends {}> = UnionToIntersection<
  {
    [K in keyof T & string]: string extends K ? never : ChildUpdateFields<K, T[K]>;
  }[keyof T & string]
>;

export type UpdateData<T> = T extends Primitive
  ? T
  : T extends {}
    ? {
        [K in keyof T]?: string extends K
          ? PartialWithFieldValue<ChildTypes<T[K]>> | FieldValue
          : UpdateData<T[K]> | FieldValue;
      } & NestedUpdateFields<T>
    : Partial<T>;

export type WithFieldValue<T> =
  | T
  | (T extends Primitive
      ? T
      : T extends {}
        ? { [K in keyof T]: WithFieldValue<T[K]> | FieldValue }
        : never);

export type FieldInput = string | FieldPath | DocumentData;

export type SetOptions = { readonly merge?: boolean } | { readonly mergeFields?: (string | FieldPath)[] };

export interface SnapshotOptions {
  readonly serverTimestamps?: "estimate" | "previous" | "none";
}

export interface FirestoreDataConverter<AppModelType, DbModelType extends DocumentData = DocumentData> {
  toFirestore(modelObject: WithFieldValue<AppModelType>): WithFieldValue<DbModelType>;
  toFirestore(
    modelObject: PartialWithFieldValue<AppModelType>,
    options: SetOptions,
  ): PartialWithFieldValue<DbModelType>;
  fromFirestore(snapshot: QueryDocumentSnapshot, options?: SnapshotOptions): AppModelType;
}

export type WhereFilterOp =
  | "=="
  | "<"
  | "<="
  | ">"
  | ">="
  | "!="
  | "array-contains"
  | "in"
  | "not-in"
  | "array-contains-any";

export type OrderByDirection = "asc" | "desc";

export type QueryConstraintType =
  | "where"
  | "orderBy"
  | "limit"
  | "limitToLast"
  | "startAt"
  | "startAfter"
  | "endAt"
  | "endBefore";

export type DocumentChangeType = "added" | "removed" | "modified";

export type AggregateType = "count" | "avg" | "sum";

export type AggregateFieldType = AggregateField<number> | AggregateField<number | null>;

export interface AggregateSpec {
  [alias: string]: AggregateFieldType;
}

export type AggregateSpecData<T extends AggregateSpec> = {
  [P in keyof T]: T[P] extends AggregateField<infer U> ? U : never;
};

export interface TransactionOptions {
  readonly maxAttempts?: number;
  readonly timeout?: number;
}

export interface FirestoreSettings {
  restBase?: string;
  host?: string;
  ssl?: boolean;
  ignoreUndefinedProperties?: boolean;
  persistence?: boolean;
  cacheSizeBytes?: number;
  serverTimestampBehavior?: "estimate" | "previous" | "none";
  localCache?: { kind: "memory" | "persistent" };
  experimentalForceLongPolling?: boolean;
  experimentalAutoDetectLongPolling?: boolean;
  experimentalLongPollingOptions?: { timeoutSeconds?: number };
}

export type EmulatorMockTokenOptions = ({ user_id: string } | { sub: string }) & { [claim: string]: unknown };

export type LogLevel = "debug" | "error" | "silent";
