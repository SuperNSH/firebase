import { parseSet, parseUpdate, type ParsedData } from "./codec";
import type { FieldPath } from "./field-path";
import type { Firestore } from "./firestore";
import type { DocumentReference } from "./reference";
import type {
  DocumentData,
  FieldInput,
  PartialWithFieldValue,
  SetOptions,
  UpdateData,
  WithFieldValue,
} from "./types";
import { failedPrecondition, invalidArgument, type WireObject } from "./wire";

export type Precondition = { exists: boolean } | { updateTime: string };

type Reference = DocumentReference<any, any>;

function write(reference: Reference, parsed: ParsedData, precondition?: Precondition): WireObject {
  return {
    update: { name: reference.name, fields: parsed.fields },
    ...(parsed.mask ? { updateMask: { fieldPaths: parsed.mask.map(String) } } : {}),
    ...(parsed.transforms.length > 0 ? { updateTransforms: parsed.transforms } : {}),
    ...(precondition ? { currentDocument: precondition } : {}),
  };
}

export function setWrite(
  reference: Reference,
  data: unknown,
  options?: SetOptions,
  precondition?: Precondition,
): WireObject {
  const { converter, firestore } = reference;
  const model: unknown = converter ? converter.toFirestore(data, options as SetOptions) : data;
  return write(reference, parseSet(firestore, model, options), precondition);
}

export function updateWrite(
  reference: Reference,
  data: unknown,
  rest: unknown[],
  precondition: Precondition = { exists: true },
): WireObject {
  return write(reference, parseUpdate(reference.firestore, data as FieldInput, rest), precondition);
}

export function deleteWrite(reference: Reference, precondition?: Precondition): WireObject {
  return { delete: reference.name, ...(precondition ? { currentDocument: precondition } : {}) };
}

export function assertSameFirestore(firestore: Firestore, reference: Reference): void {
  if (reference.firestore !== firestore) {
    throw invalidArgument("the document reference is from another Firestore instance");
  }
}

export class WriteBatch {
  private readonly writes: WireObject[] = [];
  private committed = false;

  constructor(readonly firestore: Firestore) {}

  set<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: WithFieldValue<AppModelType>,
  ): WriteBatch;
  set<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: PartialWithFieldValue<AppModelType>,
    options: SetOptions,
  ): WriteBatch;
  set(reference: Reference, data: unknown, options?: SetOptions): WriteBatch {
    return this.add(reference, () => setWrite(reference, data, options));
  }

  update<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    data: UpdateData<DbModelType>,
  ): WriteBatch;
  update<AppModelType, DbModelType extends DocumentData>(
    reference: DocumentReference<AppModelType, DbModelType>,
    field: string | FieldPath,
    value: unknown,
    ...moreFieldsAndValues: unknown[]
  ): WriteBatch;
  update(reference: Reference, data: unknown, ...rest: unknown[]): WriteBatch {
    return this.add(reference, () => updateWrite(reference, data, rest));
  }

  delete(reference: Reference): WriteBatch {
    return this.add(reference, () => deleteWrite(reference));
  }

  async commit(): Promise<void> {
    this.assertOpen();
    this.committed = true;
    await this.firestore.commit(this.writes);
  }

  private add(reference: Reference, build: () => WireObject): WriteBatch {
    this.assertOpen();
    assertSameFirestore(this.firestore, reference);
    this.writes.push(build());
    return this;
  }

  private assertOpen(): void {
    if (this.committed) throw failedPrecondition("the batch was already committed");
  }
}
