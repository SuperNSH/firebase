import { withDeadline } from "../core/deadline";
import { CODES, FirebaseError } from "../core/error";
import type { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import type { DocumentReference } from "./reference";
import { DocumentSnapshot } from "./snapshot";
import type {
  DocumentData,
  PartialWithFieldValue,
  SetOptions,
  TransactionOptions,
  UpdateData,
  WithFieldValue,
} from "./types";
import {
  ABORTED,
  ALREADY_EXISTS,
  CANCELLED,
  DEADLINE_EXCEEDED,
  FAILED_PRECONDITION,
  INTERNAL,
  RESOURCE_EXHAUSTED,
  UNAUTHENTICATED,
  UNAVAILABLE,
  UNKNOWN,
  invalidArgument,
  type WireObject,
} from "./wire";
import { assertSameFirestore, deleteWrite, setWrite, updateWrite, type Precondition } from "./write";

type Reference = DocumentReference<any, any>;

const DEFAULT_ATTEMPTS = 5;
const FIRST_DELAY_MS = 1000;
const DELAY_FACTOR = 1.5;
const MAX_DELAY_MS = 60_000;

const RETRYABLE = [
  ABORTED,
  ALREADY_EXISTS,
  CANCELLED,
  DEADLINE_EXCEEDED,
  FAILED_PRECONDITION,
  INTERNAL,
  RESOURCE_EXHAUSTED,
  UNAUTHENTICATED,
  UNAVAILABLE,
  UNKNOWN,
  CODES.network,
];

export class Transaction {
  private readonly versions = new Map<string, { name: string; updateTime: string | null }>();
  private readonly written = new Set<string>();
  private readonly writes: WireObject[] = [];

  constructor(private readonly firestore: Firestore) {}

  async get<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
  ): Promise<DocumentSnapshot<AppModelType, DbModelType>> {
    assertSameFirestore(this.firestore, reference);
    if (this.writes.length > 0) {
      throw invalidArgument("a transaction reads every document before it writes the first");
    }
    const [found] = await this.firestore.lookup([reference.path]);
    const snapshot = new DocumentSnapshot(reference, found ?? null);
    const updateTime = found?.updateTime ?? null;
    const known = this.versions.get(reference.path);
    if (known && known.updateTime !== updateTime) {
      throw new FirebaseError(ABORTED, "a document changed between two reads of the transaction");
    }
    this.versions.set(reference.path, { name: reference.name, updateTime });
    return snapshot;
  }

  set<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: WithFieldValue<AppModelType>,
  ): this;
  set<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: PartialWithFieldValue<AppModelType>,
    options: SetOptions,
  ): this;
  set(reference: Reference, data: unknown, options?: SetOptions): this {
    return this.add(reference, (precondition) => setWrite(reference, data, options, precondition));
  }

  update<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: UpdateData<DbModelType>,
  ): this;
  update<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    field: string | FieldPath,
    value: unknown,
    ...moreFieldsAndValues: unknown[]
  ): this;
  update(reference: Reference, data: unknown, ...rest: unknown[]): this {
    return this.add(reference, (precondition) => {
      if (precondition && "exists" in precondition) {
        throw invalidArgument("a transaction cannot update a document that does not exist");
      }
      return updateWrite(reference, data, rest, precondition);
    });
  }

  delete(reference: Reference): this {
    return this.add(reference, (precondition) => deleteWrite(reference, precondition));
  }

  commitWrites(): WireObject[] {
    const unwritten = [...this.versions].filter(([path]) => !this.written.has(path));
    const verified = unwritten.map(([path, { name }]) => ({
      verify: name,
      currentDocument: this.preconditionOf(path),
    }));
    return [...this.writes, ...verified];
  }

  private preconditionOf(path: string): Precondition | undefined {
    const version = this.versions.get(path);
    if (!version) return undefined;
    return version.updateTime === null ? { exists: false } : { updateTime: version.updateTime };
  }

  private add(reference: Reference, build: (precondition?: Precondition) => WireObject): this {
    assertSameFirestore(this.firestore, reference);
    const { path } = reference;
    this.writes.push(build(this.written.has(path) ? undefined : this.preconditionOf(path)));
    this.written.add(path);
    return this;
  }
}

function delay(milliseconds: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, milliseconds));
}

function isRetryable(error: unknown): boolean {
  return error instanceof FirebaseError && RETRYABLE.includes(error.code);
}

export async function runTransaction<T>(
  firestore: Firestore,
  updateFunction: (transaction: Transaction) => Promise<T>,
  options: TransactionOptions = {},
): Promise<T> {
  const { maxAttempts = DEFAULT_ATTEMPTS, timeout = 0 } = options;
  if (!Number.isInteger(maxAttempts) || maxAttempts < 1) throw invalidArgument("maxAttempts must be at least 1");
  try {
    return await withDeadline("the transaction", timeout, undefined, async (signal) => {
      for (let attempt = 1; ; attempt++) {
        const transaction = new Transaction(firestore);
        try {
          const result = await updateFunction(transaction);
          if (!signal.aborted) await firestore.commit(transaction.commitWrites());
          return result;
        } catch (error) {
          if (attempt >= maxAttempts || signal.aborted || firestore.terminated || !isRetryable(error)) throw error;
          const base = Math.min(FIRST_DELAY_MS * DELAY_FACTOR ** (attempt - 1), MAX_DELAY_MS);
          await delay(base * (0.5 + Math.random()));
          if (signal.aborted) throw error;
        }
      }
    });
  } catch (error) {
    if (timeout > 0 && error instanceof FirebaseError && error.code === CODES.timeout) {
      throw new FirebaseError(DEADLINE_EXCEEDED, `the transaction took more than ${timeout} ms`);
    }
    throw error;
  }
}
