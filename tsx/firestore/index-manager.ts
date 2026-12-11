import type { Firestore } from "./firestore";
import { invalidArgument, isObject } from "./wire";

const ORDERS = ["ASCENDING", "DESCENDING"];
const ARRAY_CONFIGS = ["CONTAINS"];

export class PersistentCacheIndexManager {
  readonly type = "PersistentCacheIndexManager";

  constructor(readonly firestore: Firestore) {}

  get autoCreation(): boolean {
    return this.firestore.indexAutoCreation;
  }
}

function parsed(configuration: unknown): unknown {
  if (typeof configuration !== "string") return configuration;
  try {
    return JSON.parse(configuration);
  } catch {
    throw invalidArgument("the index configuration is not JSON");
  }
}

export function parseIndexConfiguration(configuration: unknown): number {
  const config = parsed(configuration);
  if (!isObject(config)) throw invalidArgument("the index configuration is not an object");
  const { indexes = [] } = config;
  if (!Array.isArray(indexes)) throw invalidArgument("the index configuration's indexes are not a list");
  for (const index of indexes) {
    if (!isObject(index) || typeof index.collectionGroup !== "string" || index.collectionGroup === "") {
      throw invalidArgument("an index needs a collectionGroup");
    }
    if (!Array.isArray(index.fields) || index.fields.length === 0) throw invalidArgument("an index needs fields");
    for (const field of index.fields) {
      if (!isObject(field) || typeof field.fieldPath !== "string" || field.fieldPath === "") {
        throw invalidArgument("an index field needs a fieldPath");
      }
      const ordered = typeof field.order === "string" && ORDERS.includes(field.order);
      const contained = typeof field.arrayConfig === "string" && ARRAY_CONFIGS.includes(field.arrayConfig);
      if (ordered === contained) throw invalidArgument("an index field has an order or an arrayConfig, not both");
    }
  }
  return indexes.length;
}

export function getPersistentCacheIndexManager(firestore: Firestore): PersistentCacheIndexManager | null {
  return firestore.persistenceEnabled ? new PersistentCacheIndexManager(firestore) : null;
}

export async function enablePersistentCacheIndexAutoCreation(manager: PersistentCacheIndexManager): Promise<void> {
  manager.firestore.assertRunning();
  manager.firestore.indexAutoCreation = true;
}

export async function disablePersistentCacheIndexAutoCreation(manager: PersistentCacheIndexManager): Promise<void> {
  manager.firestore.assertRunning();
  manager.firestore.indexAutoCreation = false;
}

export async function deleteAllPersistentCacheIndexes(manager: PersistentCacheIndexManager): Promise<void> {
  manager.firestore.assertRunning();
}

export async function setIndexConfiguration(firestore: Firestore, configuration: string | object): Promise<void> {
  firestore.assertRunning();
  parseIndexConfiguration(configuration);
}
