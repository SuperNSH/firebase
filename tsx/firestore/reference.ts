import { FirebaseError, toFirebaseError } from "../core/error";
import { AggregateField, AggregateQuery, type AggregateQuerySnapshot } from "./aggregate";
import { encodeArgument } from "./codec";
import { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import { QueryCompositeFilterConstraint, QueryFieldFilterConstraint } from "./query";
import type { QueryTarget } from "./matcher";
import { offline } from "./queue";
import { DocumentSnapshot, QuerySnapshot, SnapshotMetadata } from "./snapshot";
import {
  assertNoConflict,
  assertOp,
  collectionState,
  normalizedOrders,
  structuredQuery,
  takesList,
  type Bound,
  type FieldFilter,
  type QueryFilter,
  type QueryState,
} from "./structured";
import type {
  AggregateSpec,
  DocumentData,
  FirestoreDataConverter,
  OrderByDirection,
  PartialWithFieldValue,
  SetOptions,
  UpdateData,
  WhereFilterOp,
  WithFieldValue,
} from "./types";
import { autoId } from "./auto-id";
import { invalidArgument, splitCollectionPath, splitDocPath, UNAVAILABLE, type WireObject } from "./wire";
import { deleteWrite, setWrite, updateWrite } from "./write";

export class DocumentReference<AppModelType = DocumentData, DbModelType extends DocumentData = DocumentData> {
  readonly type = "document";

  constructor(
    readonly firestore: Firestore,
    readonly segments: readonly string[],
    readonly converter: FirestoreDataConverter<AppModelType, DbModelType> | null = null,
  ) {}

  static fromJSON(firestore: Firestore, json: object): DocumentReference {
    const { type, referencePath } = json as { type?: unknown; referencePath?: unknown };
    if (type !== "firestore/documentReference/1.0" || typeof referencePath !== "string") {
      throw invalidArgument("the JSON is not a DocumentReference");
    }
    return new DocumentReference(firestore, splitDocPath(referencePath));
  }

  get id(): string {
    return this.segments[this.segments.length - 1]!;
  }

  get path(): string {
    return this.segments.join("/");
  }

  get name(): string {
    return `${this.firestore.databaseName}/documents/${this.path}`;
  }

  get parent(): CollectionReference<AppModelType, DbModelType> {
    return new CollectionReference(this.firestore, this.segments.slice(0, -1), this.converter);
  }

  collection(path: string): CollectionReference {
    return new CollectionReference(this.firestore, splitCollectionPath(`${this.path}/${path}`));
  }

  withConverter(converter: null): DocumentReference;
  withConverter<NewAppModelType, NewDbModelType extends DocumentData = DocumentData>(
    converter: FirestoreDataConverter<NewAppModelType, NewDbModelType>,
  ): DocumentReference<NewAppModelType, NewDbModelType>;
  withConverter(converter: FirestoreDataConverter<any, any> | null): DocumentReference<any, any> {
    return new DocumentReference(this.firestore, this.segments, converter);
  }

  async get(): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
    if (this.firestore.offline) return this.getFromCache();
    try {
      return await this.getFromServer();
    } catch (thrown) {
      const error = toFirebaseError(thrown);
      if (!offline(error)) throw error;
      return this.getFromCache().catch(() => {
        throw error;
      });
    }
  }

  async getFromServer(): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
    const [found] = await this.firestore.lookup([this.path]);
    return new DocumentSnapshot(this, found ?? null);
  }

  async getFromCache(): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
    const cached = await this.firestore.cachedDocument(this.path);
    if (cached === undefined) throw new FirebaseError(UNAVAILABLE, "the document is not in the cache");
    return new DocumentSnapshot(this, cached.stored, new SnapshotMetadata(true, cached.pending));
  }

  async set(
    data: WithFieldValue<AppModelType> | PartialWithFieldValue<AppModelType>,
    options?: SetOptions,
  ): Promise<void> {
    await this.firestore.write([setWrite(this, data, options)]);
  }

  async update(data: UpdateData<DbModelType> | string | FieldPath, ...rest: unknown[]): Promise<void> {
    await this.firestore.write([updateWrite(this, data, rest)]);
  }

  async delete(): Promise<void> {
    await this.firestore.write([deleteWrite(this)]);
  }

  isEqual(other: DocumentReference<any, any>): boolean {
    return (
      other instanceof DocumentReference &&
      this.firestore === other.firestore &&
      this.path === other.path &&
      this.converter === other.converter
    );
  }

  toJSON(): { type: string; referencePath: string } {
    return { type: "firestore/documentReference/1.0", referencePath: this.path };
  }

  toString(): string {
    return this.path;
  }
}

export class Query<AppModelType = DocumentData, DbModelType extends DocumentData = DocumentData> {
  readonly type: "query" | "collection" = "query";

  constructor(
    readonly firestore: Firestore,
    readonly state: QueryState,
    readonly converter: FirestoreDataConverter<AppModelType, DbModelType> | null = null,
  ) {}

  where(filter: QueryFieldFilterConstraint | QueryCompositeFilterConstraint): Query<AppModelType, DbModelType>;
  where(field: string | FieldPath, op: WhereFilterOp, value: unknown): Query<AppModelType, DbModelType>;
  where(
    field: string | FieldPath | QueryFieldFilterConstraint | QueryCompositeFilterConstraint,
    op?: WhereFilterOp,
    value?: unknown,
  ): Query<AppModelType, DbModelType> {
    const constraint =
      field instanceof QueryFieldFilterConstraint || field instanceof QueryCompositeFilterConstraint
        ? field
        : new QueryFieldFilterConstraint(field, op as WhereFilterOp, value);
    const added = this.filterOf(constraint);
    if ("composite" in added && added.filters.length === 0) return this;
    assertNoConflict(this.state.filters, added);
    return this.with({ filters: [...this.state.filters, added] });
  }

  orderBy(field: string | FieldPath, direction: OrderByDirection = "asc"): Query<AppModelType, DbModelType> {
    if (field === "") throw invalidArgument("the orderBy needs a field path");
    if (direction !== "asc" && direction !== "desc") {
      throw invalidArgument(`${String(direction)} is not a direction; asc or desc`);
    }
    if (this.state.startAt || this.state.endAt) {
      throw invalidArgument("orderBy goes before startAt, startAfter, endBefore and endAt");
    }
    const order = { field: FieldPath.of(field), descending: direction === "desc" };
    return this.with({ orders: [...this.state.orders, order] });
  }

  limit(count: number): Query<AppModelType, DbModelType> {
    return this.limited(count, false);
  }

  limitToLast(count: number): Query<AppModelType, DbModelType> {
    return this.limited(count, true);
  }

  startAt(...cursor: unknown[]): Query<AppModelType, DbModelType> {
    return this.bounded("startAt", true, cursor);
  }

  startAfter(...cursor: unknown[]): Query<AppModelType, DbModelType> {
    return this.bounded("startAt", false, cursor);
  }

  endAt(...cursor: unknown[]): Query<AppModelType, DbModelType> {
    return this.bounded("endAt", true, cursor);
  }

  endBefore(...cursor: unknown[]): Query<AppModelType, DbModelType> {
    return this.bounded("endAt", false, cursor);
  }

  withConverter(converter: null): Query;
  withConverter<NewAppModelType, NewDbModelType extends DocumentData = DocumentData>(
    converter: FirestoreDataConverter<NewAppModelType, NewDbModelType>,
  ): Query<NewAppModelType, NewDbModelType>;
  withConverter(converter: FirestoreDataConverter<any, any> | null): Query<any, any> {
    return new Query(this.firestore, this.state, converter);
  }

  async get(): Promise<QuerySnapshot<AppModelType, DbModelType>> {
    if (this.firestore.offline) return this.getFromCache();
    try {
      return await this.getFromServer();
    } catch (thrown) {
      const error = toFirebaseError(thrown);
      if (!offline(error)) throw error;
      const cached = await this.getFromCache();
      if (cached.docs.length === 0) throw error;
      return cached;
    }
  }

  async getFromServer(): Promise<QuerySnapshot<AppModelType, DbModelType>> {
    const documents = await this.firestore.runStructuredQuery(this.state.parent, this.structured());
    if (this.state.limitToLast) documents.reverse();
    return new QuerySnapshot(this, documents);
  }

  async getFromCache(): Promise<QuerySnapshot<AppModelType, DbModelType>> {
    const docs = await this.firestore.cachedQuery(this.liveTarget());
    const changes = docs.map((doc, newIndex) => ({ type: "added" as const, doc, oldIndex: -1, newIndex }));
    const metadata = new SnapshotMetadata(true, docs.some((doc) => doc.pending));
    return new QuerySnapshot(this, [], metadata, { docs, changes, fromCache: true });
  }

  liveTarget(): QueryTarget {
    return { parent: this.state.parent.join("/"), query: this.structured(), limitToLast: this.state.limitToLast };
  }

  count(): AggregateQuery<{ count: AggregateField<number> }, AppModelType, DbModelType> {
    return this.aggregate({ count: new AggregateField<number>("count") });
  }

  aggregate<Spec extends AggregateSpec>(spec: Spec): AggregateQuery<Spec, AppModelType, DbModelType> {
    return new AggregateQuery(this, spec);
  }

  structured(): WireObject {
    return structuredQuery(this.state);
  }

  isEqual(other: Query<any, any>): boolean {
    return (
      other instanceof Query &&
      this.type === other.type &&
      this.firestore === other.firestore &&
      this.converter === other.converter &&
      JSON.stringify(this.state) === JSON.stringify(other.state)
    );
  }

  private with(changes: Partial<QueryState>): Query<AppModelType, DbModelType> {
    return new Query(this.firestore, { ...this.state, ...changes }, this.converter);
  }

  private limited(count: number, last: boolean): Query<AppModelType, DbModelType> {
    if (!Number.isInteger(count) || count < 1) throw invalidArgument("limit must be at least 1");
    return this.with({ limit: count, limitToLast: last });
  }

  private filterOf(constraint: QueryFieldFilterConstraint | QueryCompositeFilterConstraint): QueryFilter {
    if (constraint instanceof QueryFieldFilterConstraint) return this.fieldFilter(constraint);
    const filters = constraint.constraints.map((inner) => this.filterOf(inner));
    return { composite: constraint.type === "or" ? "OR" : "AND", filters };
  }

  private fieldFilter({ field, op, value }: QueryFieldFilterConstraint): FieldFilter {
    if (!field) throw invalidArgument("the where filter needs a field path");
    assertOp(op);
    const path = FieldPath.of(field);
    const encoded = (item: unknown) =>
      path.isDocumentId ? this.documentIdValue(item) : encodeArgument(item, this.firestore);
    if (path.isDocumentId && op.startsWith("array-contains")) {
      throw invalidArgument(`a document id cannot be used with \`${op}\``);
    }
    if (!takesList(op)) return { field: path, op, value: encoded(value) };
    if (!Array.isArray(value)) throw invalidArgument(`\`${op}\` needs an array value`);
    if (value.length === 0) throw invalidArgument(`\`${op}\` needs an array that is not empty`);
    return { field: path, op, value: { arrayValue: { values: value.map(encoded) } } };
  }

  private documentIdValue(value: unknown): WireObject {
    if (value instanceof DocumentReference) return encodeArgument(value, this.firestore);
    const { parent, collectionId, allDescendants } = this.state;
    if (typeof value !== "string" || value === "" || (!allDescendants && value.includes("/"))) {
      throw invalidArgument("a document id in a query is a string without a slash, or a DocumentReference");
    }
    const path = allDescendants ? [...parent, value] : [...parent, collectionId, value];
    const document = new DocumentReference(this.firestore, splitDocPath(path.join("/")));
    return encodeArgument(document, this.firestore);
  }

  private bounded(edge: "startAt" | "endAt", inclusive: boolean, cursor: unknown[]): Query<AppModelType, DbModelType> {
    const [snapshot] = cursor;
    if (snapshot instanceof DocumentSnapshot) {
      if (cursor.length > 1) throw invalidArgument("a cursor is one document or a list of field values");
      const orders = normalizedOrders(this.state, FieldPath.documentId());
      const bound: Bound = { inclusive, values: orders.map(({ field }) => snapshot.cursorValue(field)) };
      return this.with({ orders, [edge]: bound });
    }
    const { orders } = this.state;
    if (cursor.length === 0) throw invalidArgument("a cursor needs a document or at least one value");
    if (cursor.length > orders.length) throw invalidArgument("a cursor has more values than the query has orderBy");
    const values = cursor.map((value, index) =>
      orders[index]!.field.isDocumentId ? this.documentIdValue(value) : encodeArgument(value, this.firestore),
    );
    return this.with({ [edge]: { inclusive, values } });
  }
}

export class CollectionReference<
  AppModelType = DocumentData,
  DbModelType extends DocumentData = DocumentData,
> extends Query<AppModelType, DbModelType> {
  override readonly type = "collection";

  constructor(
    firestore: Firestore,
    readonly segments: readonly string[],
    converter: FirestoreDataConverter<AppModelType, DbModelType> | null = null,
  ) {
    super(firestore, collectionState([...segments]), converter);
  }

  get id(): string {
    return this.segments[this.segments.length - 1]!;
  }

  get path(): string {
    return this.segments.join("/");
  }

  get parent(): DocumentReference | null {
    return this.segments.length === 1 ? null : new DocumentReference(this.firestore, this.segments.slice(0, -1));
  }

  doc(path: string = autoId()): DocumentReference<AppModelType, DbModelType> {
    return new DocumentReference(this.firestore, splitDocPath(`${this.path}/${path}`), this.converter);
  }

  async add(data: WithFieldValue<AppModelType>): Promise<DocumentReference<AppModelType, DbModelType>> {
    const reference = this.doc();
    await this.firestore.write([setWrite(reference, data, undefined, { exists: false })]);
    return reference;
  }

  override withConverter(converter: null): CollectionReference;
  override withConverter<NewAppModelType, NewDbModelType extends DocumentData = DocumentData>(
    converter: FirestoreDataConverter<NewAppModelType, NewDbModelType>,
  ): CollectionReference<NewAppModelType, NewDbModelType>;
  override withConverter(converter: FirestoreDataConverter<any, any> | null): CollectionReference<any, any> {
    return new CollectionReference(this.firestore, this.segments, converter);
  }
}
