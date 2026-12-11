import { decodeFields, decodeValue } from "./codec";
import type { LiveChange, ViewDoc } from "./engine";
import { FieldPath } from "./field-path";
import { DocumentReference, type Query } from "./reference";
import type { DocumentChangeType, DocumentData, SnapshotOptions } from "./types";
import { Timestamp } from "./values";
import { invalidArgument, invalidResponse, isObject, pathFromName, type WireObject } from "./wire";

export interface StoredDocument {
  segments: string[];
  fields: WireObject;
  createTime: Timestamp | null;
  updateTime: string | null;
}

function time(value: unknown): Timestamp | null {
  return value === undefined ? null : Timestamp.fromWire(value);
}

export function storedDocument(document: unknown): StoredDocument {
  if (!isObject(document)) throw invalidResponse("the document answered without a name");
  const { name, fields = {}, createTime, updateTime } = document;
  if (!isObject(fields)) throw invalidResponse("the document's fields are not an object");
  return {
    segments: pathFromName(name),
    fields,
    createTime: time(createTime),
    updateTime: typeof updateTime === "string" ? updateTime : null,
  };
}

export function liveStored(doc: ViewDoc): StoredDocument {
  return {
    segments: doc.path.split("/"),
    fields: doc.fields,
    createTime: time(doc.createTime ?? undefined),
    updateTime: doc.updateTime,
  };
}

export class SnapshotMetadata {
  constructor(
    readonly fromCache: boolean,
    readonly hasPendingWrites: boolean,
  ) {}

  isEqual(other: SnapshotMetadata): boolean {
    return (
      other instanceof SnapshotMetadata &&
      this.fromCache === other.fromCache &&
      this.hasPendingWrites === other.hasPendingWrites
    );
  }
}

const FROM_SERVER = new SnapshotMetadata(false, false);

export class DocumentSnapshot<AppModelType = DocumentData, DbModelType extends DocumentData = DocumentData> {
  readonly createTime: Timestamp | null;
  readonly updateTime: Timestamp | null;

  constructor(
    readonly ref: DocumentReference<AppModelType, DbModelType>,
    private readonly stored: StoredDocument | null,
    readonly metadata: SnapshotMetadata = FROM_SERVER,
  ) {
    decodeFields(stored?.fields, ref.firestore);
    this.createTime = stored?.createTime ?? null;
    this.updateTime = stored?.updateTime ? Timestamp.fromWire(stored.updateTime) : null;
  }

  get id(): string {
    return this.ref.id;
  }

  exists(): this is QueryDocumentSnapshot<AppModelType, DbModelType> {
    return this.stored !== null;
  }

  data(options?: SnapshotOptions): AppModelType | undefined {
    if (!this.stored) return undefined;
    const { converter, firestore, segments } = this.ref;
    if (!converter) return decodeFields(this.stored.fields, firestore) as AppModelType;
    const plain = new QueryDocumentSnapshot(new DocumentReference(firestore, segments), this.stored);
    return converter.fromFirestore(plain, options);
  }

  get(field: string | FieldPath, _options?: SnapshotOptions): any {
    const wire = this.wireAt(FieldPath.of(field));
    return wire === undefined ? undefined : decodeValue(wire, this.ref.firestore);
  }

  cursorValue(field: FieldPath): WireObject {
    if (!this.stored) throw invalidArgument("a query cannot start or end at a document that does not exist");
    if (field.isDocumentId) return { referenceValue: this.ref.name };
    const wire = this.wireAt(field);
    if (!isObject(wire)) {
      throw invalidArgument(`the document of the cursor has no field \`${field}\`, which the query orders by`);
    }
    return wire;
  }

  isEqual(other: DocumentSnapshot<any, any>): boolean {
    return (
      other instanceof DocumentSnapshot &&
      this.ref.isEqual(other.ref) &&
      this.metadata.isEqual(other.metadata) &&
      canonical(this.stored?.fields ?? null) === canonical(other.stored?.fields ?? null)
    );
  }

  private wireAt(field: FieldPath): unknown {
    let fields: unknown = this.stored?.fields;
    let wire: unknown;
    for (const segment of field.segments) {
      if (!isObject(fields) || !Object.hasOwn(fields, segment)) return undefined;
      wire = fields[segment];
      fields = isObject(wire) && isObject(wire.mapValue) ? wire.mapValue.fields : undefined;
    }
    return wire;
  }
}

function canonical(value: unknown): string {
  return JSON.stringify(value, (_, inner: unknown) =>
    isObject(inner) ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => (a < b ? -1 : 1))) : inner,
  );
}

export class QueryDocumentSnapshot<
  AppModelType = DocumentData,
  DbModelType extends DocumentData = DocumentData,
> extends DocumentSnapshot<AppModelType, DbModelType> {
  override data(options?: SnapshotOptions): AppModelType {
    return super.data(options) as AppModelType;
  }
}

export interface DocumentChange<AppModelType = DocumentData, DbModelType extends DocumentData = DocumentData> {
  readonly type: DocumentChangeType;
  readonly doc: QueryDocumentSnapshot<AppModelType, DbModelType>;
  readonly oldIndex: number;
  readonly newIndex: number;
}

export interface LiveView {
  docs: ViewDoc[];
  changes: LiveChange[];
  fromCache: boolean;
}

export class QuerySnapshot<AppModelType = DocumentData, DbModelType extends DocumentData = DocumentData> {
  readonly docs: QueryDocumentSnapshot<AppModelType, DbModelType>[];
  private readonly changes: DocumentChange<AppModelType, DbModelType>[] | null = null;

  constructor(
    readonly query: Query<AppModelType, DbModelType>,
    documents: StoredDocument[],
    readonly metadata: SnapshotMetadata = FROM_SERVER,
    live: LiveView | null = null,
  ) {
    const { firestore, converter } = query;
    const snapshot = (stored: StoredDocument, pending = false) =>
      new QueryDocumentSnapshot<AppModelType, DbModelType>(
        new DocumentReference(firestore, stored.segments, converter),
        stored,
        live ? new SnapshotMetadata(live.fromCache, pending) : FROM_SERVER,
      );
    this.docs = live
      ? live.docs.map((doc) => snapshot(liveStored(doc), doc.pending))
      : documents.map((stored) => snapshot(stored));
    if (live) {
      this.changes = live.changes.map(({ type, doc, oldIndex, newIndex }) => ({
        type,
        doc: newIndex >= 0 ? this.docs[newIndex] ?? snapshot(liveStored(doc), doc.pending) : snapshot(liveStored(doc), doc.pending),
        oldIndex,
        newIndex,
      }));
    }
  }

  get size(): number {
    return this.docs.length;
  }

  get empty(): boolean {
    return this.docs.length === 0;
  }

  forEach(
    callback: (result: QueryDocumentSnapshot<AppModelType, DbModelType>) => void,
    thisArg?: unknown,
  ): void {
    this.docs.forEach((doc) => callback.call(thisArg, doc));
  }

  docChanges(): DocumentChange<AppModelType, DbModelType>[] {
    return this.changes ?? this.docs.map((doc, newIndex) => ({ type: "added", doc, oldIndex: -1, newIndex }));
  }

  isEqual(other: QuerySnapshot<any, any>): boolean {
    return (
      other instanceof QuerySnapshot &&
      this.query.isEqual(other.query) &&
      this.metadata.isEqual(other.metadata) &&
      this.size === other.size &&
      this.docs.every((doc, index) => doc.isEqual(other.docs[index]!))
    );
  }
}
