import * as pipelines from "./pipelines";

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
export { LoadBundleTask, applyBundle, readBundle } from "./bundle";
export type { BundleData, BundleElement, LoadBundleTaskProgress, TaskState } from "./bundle";
export { LocalCache } from "./cache";
export type { NamedQueryRecord, SavedCache } from "./cache";
export {
  PersistentCacheIndexManager,
  deleteAllPersistentCacheIndexes,
  disablePersistentCacheIndexAutoCreation,
  enablePersistentCacheIndexAutoCreation,
  getPersistentCacheIndexManager,
  parseIndexConfiguration,
  setIndexConfiguration,
} from "./index-manager";
export {
  AggregateFunction,
  AliasedAggregate,
  AliasedExpression,
  BooleanExpression,
  Constant,
  Expression,
  Field,
  FunctionExpression,
  Ordering,
  Variable,
} from "./expression";
export type { Selectable } from "./expression";
export { Pipeline, PipelineResult, PipelineSnapshot, PipelineSource, execute, pipelineResultEqual } from "./pipeline";
export type {
  AggregateOptions,
  FindNearestOptions,
  PipelineExecuteOptions,
  SampleOptions,
  SearchOptions,
} from "./pipeline";
export { pipelines };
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
  clearIndexedDbPersistence,
  clearPersistence,
  collection,
  collectionGroup,
  connectFirestoreEmulator,
  deleteDoc,
  doc,
  getAggregateFromServer,
  getCountFromServer,
  getDoc,
  getDocFromCache,
  getDocFromServer,
  getDocs,
  getDocsFromCache,
  getDocsFromServer,
  loadBundle,
  namedQuery,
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
