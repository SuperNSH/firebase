export {
  ABORTED,
  ALREADY_EXISTS,
  CANCELLED,
  DATA_LOSS,
  DEADLINE_EXCEEDED,
  DEFAULT_DATABASE,
  EMULATOR_BASE,
  EMULATOR_PORT,
  FAILED_PRECONDITION,
  INTERNAL,
  INVALID_ARGUMENT_CODE,
  INVALID_DATA,
  INVALID_RESPONSE,
  NOT_FOUND,
  OUT_OF_RANGE,
  PERMISSION_DENIED,
  PRODUCTION_BASE,
  RESOURCE_EXHAUSTED,
  UNAUTHENTICATED,
  UNAVAILABLE,
  UNIMPLEMENTED,
  UNKNOWN,
  encodeSegment,
  ensureOk,
  errorForResponse,
  idFromName,
  invalidArgument,
  invalidData,
  invalidResponse,
  parseBody,
  splitCollectionPath,
  splitDocPath,
} from "./wire";
export { decodeFields, decodeValue, encodeValue } from "./codec";
export { FieldPath, documentId } from "./field-path";
export { FieldValue, arrayRemove, arrayUnion, deleteField, increment, serverTimestamp } from "./field-value";
export { Bytes, GeoPoint, Timestamp, VectorValue, vector } from "./values";
export {
  CACHE_SIZE_UNLIMITED,
  Firestore,
  firestore,
  getFirestore,
  initializeFirestore,
} from "./firestore";
export type { DocSnapshot, FirestoreQuery, OrderBy, QueryDoc, WhereFilter } from "./firestore";
export { CollectionReference, DocumentReference, Query } from "./reference";
export { DocumentSnapshot, QueryDocumentSnapshot, QuerySnapshot, SnapshotMetadata } from "./snapshot";
export type { DocumentChange } from "./snapshot";
export {
  Filter,
  QueryCompositeFilterConstraint,
  QueryConstraint,
  QueryEndAtConstraint,
  QueryFieldFilterConstraint,
  QueryLimitConstraint,
  QueryOrderByConstraint,
  QueryStartAtConstraint,
  and,
  endAt,
  endBefore,
  limit,
  limitToLast,
  or,
  orderBy,
  query,
  startAfter,
  startAt,
  where,
} from "./query";
export type { QueryFilterConstraint, QueryNonFilterConstraint } from "./query";
export {
  AggregateField,
  AggregateQuery,
  AggregateQuerySnapshot,
  aggregateFieldEqual,
  aggregateQuerySnapshotEqual,
  average,
  count,
  sum,
} from "./aggregate";
export { Transaction, runTransaction } from "./transaction";
export {
  disableNetwork,
  enableNetwork,
  getListenStats,
  onSnapshot,
  onSnapshotsInSync,
  waitForPendingWrites,
} from "./listen";
export type { SnapshotListenOptions, SnapshotObserver, Unsubscribe } from "./listen";
export type { ListenStats } from "./live";
export { LiveEngine, codeForStatus } from "./engine";
export type { LiveChange, LiveError, Outcome, Raised, ViewDoc } from "./engine";
export type { LiveDoc, LiveTarget } from "./matcher";
export { compareValues } from "./order";
export { applyWrite } from "./mutation";
export { ChunkParser, forwardBody } from "./channel";
export { WriteBatch } from "./write";
export {
  addDoc,
  collection,
  collectionGroup,
  connectFirestoreEmulator,
  deleteDoc,
  doc,
  getAggregateFromServer,
  getCountFromServer,
  getDoc,
  getDocFromServer,
  getDocs,
  getDocsFromServer,
  queryEqual,
  refEqual,
  setDoc,
  setLogLevel,
  snapshotEqual,
  terminate,
  updateDoc,
  writeBatch,
} from "./modular";
export { SDK_VERSION } from "../core/version";
export type {
  AggregateFieldType,
  AggregateSpec,
  AggregateSpecData,
  AggregateType,
  DocumentChangeType,
  DocumentData,
  EmulatorMockTokenOptions,
  FirestoreDataConverter,
  FirestoreSettings,
  LogLevel,
  OrderByDirection,
  OrderByDirection as Direction,
  PartialWithFieldValue,
  QueryConstraintType,
  SetOptions,
  SnapshotOptions,
  TransactionOptions,
  UpdateData,
  WhereFilterOp,
  WhereFilterOp as WhereOp,
  WithFieldValue,
} from "./types";

export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
