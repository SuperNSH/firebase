import { setLogLevel as setCoreLogLevel } from "../core/log";
import type { AggregateQuerySnapshot, AggregateField } from "./aggregate";
import type { BundleData, LoadBundleTask } from "./bundle";
import type { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import type { CollectionReference, DocumentReference, Query } from "./reference";
import type { DocumentSnapshot, QuerySnapshot } from "./snapshot";
import type {
  AggregateSpec,
  DocumentData,
  EmulatorMockTokenOptions,
  LogLevel,
  PartialWithFieldValue,
  SetOptions,
  UpdateData,
  WithFieldValue,
} from "./types";
import { invalidArgument } from "./wire";
import type { WriteBatch } from "./write";

export function doc(parent: Firestore, path: string, ...segments: string[]): DocumentReference;
export function doc<AppModelType, DbModelType extends DocumentData>(
  parent: CollectionReference<AppModelType, DbModelType>,
  path?: string,
  ...segments: string[]
): DocumentReference<AppModelType, DbModelType>;
export function doc(
  parent: DocumentReference<any, any>,
  path: string,
  ...segments: string[]
): DocumentReference;
export function doc(
  parent: Firestore | CollectionReference<any, any> | DocumentReference<any, any>,
  path?: string,
  ...segments: string[]
): DocumentReference<any, any> {
  const relative = path === undefined ? undefined : [path, ...segments].join("/");
  if (parent.type === "collection") return parent.doc(relative);
  if (relative === undefined) throw invalidArgument("a document needs a path");
  return parent.type === "firestore" ? parent.doc(relative) : parent.firestore.doc(`${parent.path}/${relative}`);
}

export function collection(
  parent: Firestore | CollectionReference<any, any> | DocumentReference<any, any>,
  path: string,
  ...segments: string[]
): CollectionReference {
  const relative = [path, ...segments].join("/");
  if (parent.type === "firestore") return parent.collection(relative);
  return parent.firestore.collection(`${parent.path}/${relative}`);
}

export function collectionGroup(firestore: Firestore, collectionId: string): Query {
  return firestore.collectionGroup(collectionId);
}

export async function getDoc<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
  return reference.get();
}

export async function getDocFromServer<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
  return reference.getFromServer();
}

export async function getDocFromCache<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
  return reference.getFromCache();
}

export async function getDocs<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
): Promise<QuerySnapshot<AppModelType, DbModelType>> {
  return query.get();
}

export async function getDocsFromServer<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
): Promise<QuerySnapshot<AppModelType, DbModelType>> {
  return query.getFromServer();
}

export async function getDocsFromCache<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
): Promise<QuerySnapshot<AppModelType, DbModelType>> {
  return query.getFromCache();
}

export function setDoc<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  data: WithFieldValue<AppModelType>,
): Promise<void>;
export function setDoc<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  data: PartialWithFieldValue<AppModelType>,
  options: SetOptions,
): Promise<void>;
export async function setDoc(
  reference: DocumentReference<any, any>,
  data: DocumentData,
  options?: SetOptions,
): Promise<void> {
  await reference.set(data, options);
}

export function updateDoc<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  data: UpdateData<DbModelType>,
): Promise<void>;
export function updateDoc<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  field: string | FieldPath,
  value: unknown,
  ...moreFieldsAndValues: unknown[]
): Promise<void>;
export async function updateDoc(
  reference: DocumentReference<any, any>,
  data: DocumentData | string | FieldPath,
  ...rest: unknown[]
): Promise<void> {
  await reference.update(data, ...rest);
}

export async function addDoc<AppModelType, DbModelType extends DocumentData>(
  reference: CollectionReference<AppModelType, DbModelType>,
  data: WithFieldValue<AppModelType>,
): Promise<DocumentReference<AppModelType, DbModelType>> {
  return reference.add(data);
}

export async function deleteDoc(reference: DocumentReference<any, any>): Promise<void> {
  await reference.delete();
}

export function writeBatch(firestore: Firestore): WriteBatch {
  return firestore.batch();
}

export async function getCountFromServer<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
): Promise<AggregateQuerySnapshot<{ count: AggregateField<number> }, AppModelType, DbModelType>> {
  return query.count().get();
}

export async function getAggregateFromServer<
  Spec extends AggregateSpec,
  AppModelType,
  DbModelType extends DocumentData,
>(
  query: Query<AppModelType, DbModelType>,
  spec: Spec,
): Promise<AggregateQuerySnapshot<Spec, AppModelType, DbModelType>> {
  return query.aggregate(spec).get();
}

type Reference = DocumentReference<any, any> | CollectionReference<any, any>;
type Snapshot = DocumentSnapshot<any, any> | QuerySnapshot<any, any>;

export function refEqual(left: Reference, right: Reference): boolean {
  return left.isEqual(right as DocumentReference & CollectionReference);
}

export function queryEqual(left: Query<any, any>, right: Query<any, any>): boolean {
  return left.isEqual(right);
}

export function snapshotEqual(left: Snapshot, right: Snapshot): boolean {
  return left.isEqual(right as DocumentSnapshot & QuerySnapshot);
}

export function connectFirestoreEmulator(
  firestore: Firestore,
  host: string,
  port: number,
  options?: { mockUserToken?: EmulatorMockTokenOptions | string },
): void {
  firestore.useEmulator(host, port, options);
}

export function terminate(firestore: Firestore): Promise<void> {
  return firestore.terminate();
}

export function clearPersistence(firestore: Firestore): Promise<void> {
  return firestore.clearPersistence();
}

export function clearIndexedDbPersistence(firestore: Firestore): Promise<void> {
  return firestore.clearPersistence();
}

export function loadBundle(firestore: Firestore, bundleData: BundleData): LoadBundleTask {
  return firestore.loadBundle(bundleData);
}

export function namedQuery(firestore: Firestore, name: string): Promise<Query | null> {
  return firestore.namedQuery(name);
}

export function setLogLevel(level: LogLevel): void {
  setCoreLogLevel(level);
}
