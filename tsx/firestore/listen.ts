import type { FirebaseError } from "../core/error";
import type { Raised } from "./engine";
import type { Firestore } from "./firestore";
import type { ListenStats } from "./live";
import { DocumentReference, type Query } from "./reference";
import { DocumentSnapshot, liveStored, QuerySnapshot, SnapshotMetadata } from "./snapshot";
import type { DocumentData } from "./types";

export interface SnapshotListenOptions {
  readonly includeMetadataChanges?: boolean;
  readonly source?: "default" | "cache";
}

export type Unsubscribe = () => void;

export interface SnapshotObserver<T> {
  next?: (snapshot: T) => void;
  error?: (error: FirebaseError) => void;
  complete?: () => void;
}

type Callback<T> = (snapshot: T) => void;
type ErrorCallback = (error: FirebaseError) => void;

function isObserver(value: unknown): value is SnapshotObserver<unknown> {
  if (typeof value !== "object" || value === null) return false;
  const { next, error, complete } = value as Record<string, unknown>;
  return typeof next === "function" || typeof error === "function" || typeof complete === "function";
}

function observerOf<T>(args: unknown[]): [SnapshotListenOptions, SnapshotObserver<T>] {
  const options = !isObserver(args[0]) && typeof args[0] === "object" && args[0] !== null ? args.shift() : {};
  const first = args[0];
  const observer = isObserver(first)
    ? (first as SnapshotObserver<T>)
    : { next: first as Callback<T> | undefined, error: args[1] as ErrorCallback | undefined };
  return [options as SnapshotListenOptions, observer];
}

export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  observer: SnapshotObserver<DocumentSnapshot<AppModelType, DbModelType>>,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  options: SnapshotListenOptions,
  observer: SnapshotObserver<DocumentSnapshot<AppModelType, DbModelType>>,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  onNext: Callback<DocumentSnapshot<AppModelType, DbModelType>>,
  onError?: ErrorCallback,
  onCompletion?: () => void,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  reference: DocumentReference<AppModelType, DbModelType>,
  options: SnapshotListenOptions,
  onNext: Callback<DocumentSnapshot<AppModelType, DbModelType>>,
  onError?: ErrorCallback,
  onCompletion?: () => void,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
  observer: SnapshotObserver<QuerySnapshot<AppModelType, DbModelType>>,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
  options: SnapshotListenOptions,
  observer: SnapshotObserver<QuerySnapshot<AppModelType, DbModelType>>,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
  onNext: Callback<QuerySnapshot<AppModelType, DbModelType>>,
  onError?: ErrorCallback,
  onCompletion?: () => void,
): Unsubscribe;
export function onSnapshot<AppModelType, DbModelType extends DocumentData>(
  query: Query<AppModelType, DbModelType>,
  options: SnapshotListenOptions,
  onNext: Callback<QuerySnapshot<AppModelType, DbModelType>>,
  onError?: ErrorCallback,
  onCompletion?: () => void,
): Unsubscribe;
export function onSnapshot(source: DocumentReference<any, any> | Query<any, any>, ...args: unknown[]): Unsubscribe {
  const [options, observer] = observerOf<any>(args);
  const includeMetadataChanges = options.includeMetadataChanges === true;
  const failed = (error: FirebaseError) => observer.error?.(error);
  if (source instanceof DocumentReference) {
    const next = (raised: Raised) => {
      const [doc] = raised.docs;
      const metadata = new SnapshotMetadata(raised.fromCache, raised.hasPendingWrites);
      observer.next?.(new DocumentSnapshot(source, doc ? liveStored(doc) : null, metadata));
    };
    return source.firestore.live.listen({ document: source.path }, includeMetadataChanges, next, failed);
  }
  const target = { parent: source.state.parent.join("/"), query: source.structured(), limitToLast: source.state.limitToLast };
  const next = (raised: Raised) => {
    const metadata = new SnapshotMetadata(raised.fromCache, raised.hasPendingWrites);
    observer.next?.(new QuerySnapshot(source, [], metadata, raised));
  };
  return source.firestore.live.listen(target, includeMetadataChanges, next, failed);
}

export function onSnapshotsInSync(firestore: Firestore, observer: SnapshotObserver<void> | (() => void)): Unsubscribe {
  const callback = typeof observer === "function" ? observer : () => observer.next?.();
  return firestore.onSnapshotsInSync(callback);
}

export function enableNetwork(firestore: Firestore): Promise<void> {
  return firestore.enableNetwork();
}

export function disableNetwork(firestore: Firestore): Promise<void> {
  return firestore.disableNetwork();
}

export function waitForPendingWrites(firestore: Firestore): Promise<void> {
  return firestore.waitForPendingWrites();
}

export function getListenStats(firestore: Firestore): ListenStats {
  return firestore.listenStats();
}
