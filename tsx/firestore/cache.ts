import { newestThatFit, utf8Length } from "../core/saved";
import { autoId } from "./auto-id";
import { arrange, matches, type LiveDoc, type QueryTarget } from "./matcher";
import { applyWrite, writePath } from "./mutation";
import { compareTimes } from "./order";
import { isObject, pathFromName, type WireObject } from "./wire";

export interface NamedQueryRecord {
  name: string;
  parent: string;
  query: WireObject;
  limitToLast: boolean;
  readTime: string | null;
}

export interface BundleRecord {
  id: string;
  createTime: string | null;
}

export interface SavedDocument {
  path: string;
  fields?: WireObject;
  createTime?: string | null;
  updateTime?: string | null;
  missing?: boolean;
}

export interface BatchMeta {
  key: string;
  transaction: string | null;
  sent: boolean;
  baseline: WireObject | null;
}

export type Unsent = [WireObject[], BatchMeta];

export interface SavedCache {
  documents: SavedDocument[];
  namedQueries: NamedQueryRecord[];
  bundles: BundleRecord[];
  writes: WireObject[][];
  batches: BatchMeta[];
}

export function newBatchMeta(): BatchMeta {
  return { key: autoId(), transaction: null, sent: false, baseline: null };
}

function metaOf(saved: unknown): BatchMeta {
  if (!isObject(saved) || typeof saved.key !== "string") return newBatchMeta();
  return {
    key: saved.key,
    transaction: typeof saved.transaction === "string" ? saved.transaction : null,
    sent: saved.sent === true,
    baseline: isObject(saved.baseline) ? saved.baseline : null,
  };
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

export interface Overlaid {
  doc: LiveDoc | null;
  pending: boolean;
}

export type Overlay = (path: string, doc: LiveDoc | null) => Overlaid;

export interface CachedView {
  docs: (LiveDoc & { pending: boolean })[];
}

const unchanged: Overlay = (_, doc) => ({ doc, pending: false });

function savedOf(path: string, doc: LiveDoc | null): SavedDocument {
  if (!doc) return { path, missing: true };
  return { path, fields: doc.fields, createTime: doc.createTime, updateTime: doc.updateTime };
}

function docOf(saved: unknown): [string, LiveDoc | null] | null {
  if (!isObject(saved) || typeof saved.path !== "string") return null;
  if (saved.missing === true) return [saved.path, null];
  const time = (value: unknown) => (typeof value === "string" ? value : null);
  const fields = isObject(saved.fields) ? saved.fields : {};
  return [saved.path, { path: saved.path, fields, createTime: time(saved.createTime), updateTime: time(saved.updateTime) }];
}

export const MAX_CACHED_DOCUMENTS = 10_000;

export function wireDoc(document: WireObject): LiveDoc {
  const time = (value: unknown) => (typeof value === "string" ? value : null);
  return {
    path: pathFromName(document.name).join("/"),
    fields: isObject(document.fields) ? document.fields : {},
    createTime: time(document.createTime),
    updateTime: time(document.updateTime),
  };
}

export class LocalCache {
  private readonly documents = new Map<string, LiveDoc | null>();
  private readonly namedQueries = new Map<string, NamedQueryRecord>();
  private readonly bundles = new Map<string, BundleRecord>();
  private readonly pending = new Map<number, Unsent>();
  private saved: Unsent[] = [];

  constructor(
    readonly databaseName: string,
    private readonly maxDocuments = MAX_CACHED_DOCUMENTS,
  ) {}

  get size(): number {
    return this.documents.size;
  }

  remember(path: string, doc: LiveDoc | null): void {
    const known = this.documents.get(path);
    const newer = known?.updateTime && doc?.updateTime && compareTimes(known.updateTime, doc.updateTime) > 0;
    if (newer) return;
    this.documents.delete(path);
    this.documents.set(path, doc ? { path, fields: doc.fields, createTime: doc.createTime, updateTime: doc.updateTime } : null);
    for (const oldest of this.documents.keys()) {
      if (this.documents.size <= this.maxDocuments) break;
      this.documents.delete(oldest);
    }
  }

  lookup(path: string): LiveDoc | null | undefined {
    return this.documents.get(path);
  }

  read(path: string, overlay: Overlay = unchanged): Overlaid | undefined {
    const known = this.documents.get(path);
    const overlaid = overlay(path, known ?? null);
    if (known === undefined && !overlaid.pending) return undefined;
    return overlaid;
  }

  query(target: QueryTarget, overlay: Overlay = unchanged, written: string[] = []): CachedView {
    const paths = new Set([...this.documents.keys(), ...written]);
    const docs: (LiveDoc & { pending: boolean })[] = [];
    for (const path of paths) {
      const { doc, pending } = overlay(path, this.documents.get(path) ?? null);
      if (doc && matches(target, doc, this.databaseName)) docs.push({ ...doc, pending });
    }
    return { docs: arrange(target, docs, this.databaseName) };
  }

  acknowledge(writes: WireObject[], commitTime: string | null): void {
    for (const write of writes) {
      const path = writePath(write);
      const known = this.documents.get(path);
      if (Array.isArray(write.updateTransforms) && write.updateTransforms.length > 0) {
        this.documents.delete(path);
        continue;
      }
      const whole = typeof write.delete === "string" || !isObject(write.updateMask);
      if (known === undefined && !whole) continue;
      const doc = applyWrite(known ?? null, write, path);
      if (doc && commitTime) doc.updateTime = commitTime;
      this.documents.delete(path);
      this.documents.set(path, doc);
    }
  }

  addPending(id: number, writes: WireObject[]): void {
    this.pending.set(id, [writes, newBatchMeta()]);
  }

  setMeta(id: number, meta: BatchMeta): void {
    const batch = this.pending.get(id);
    if (batch) batch[1] = { ...meta };
  }

  dropPending(): void {
    this.pending.clear();
  }

  removePending(id: number): void {
    this.pending.delete(id);
  }

  pendingWrites(): WireObject[][] {
    return [...this.pending.values()].map(([writes]) => writes);
  }

  takeSavedWrites(): WireObject[][] {
    return this.takeUnsent().map(([writes]) => writes);
  }

  takeUnsent(): Unsent[] {
    const saved = this.saved;
    this.saved = [];
    return saved;
  }

  get hasUnsent(): boolean {
    return this.saved.length > 0;
  }

  keepUnsent(unsent: Unsent[]): void {
    this.saved = unsent;
  }

  merge(held: LocalCache): void {
    for (const [path, doc] of held.documents) this.remember(path, doc);
    for (const [name, record] of held.namedQueries) this.namedQueries.set(name, record);
    for (const [id, record] of held.bundles) this.bundles.set(id, record);
    for (const [id, batch] of held.pending) this.pending.set(id, batch);
    this.saved.push(...held.saved);
  }

  saveNamedQuery(record: NamedQueryRecord): void {
    this.namedQueries.set(record.name, record);
  }

  namedQuery(name: string): NamedQueryRecord | undefined {
    return this.namedQueries.get(name);
  }

  bundle(id: string): BundleRecord | undefined {
    return this.bundles.get(id);
  }

  saveBundle(record: BundleRecord): void {
    this.bundles.set(record.id, record);
  }

  clear(): void {
    this.documents.clear();
    this.namedQueries.clear();
    this.bundles.clear();
    this.pending.clear();
    this.saved = [];
  }

  private unsent(): { writes: WireObject[][]; batches: BatchMeta[] } {
    const all = [...this.saved, ...this.pending.values()];
    return { writes: all.map(([writes]) => writes), batches: all.map(([, meta]) => meta) };
  }

  save(): SavedCache {
    return {
      documents: [...this.documents].map(([path, doc]) => savedOf(path, doc)),
      namedQueries: [...this.namedQueries.values()],
      bundles: [...this.bundles.values()],
      ...this.unsent(),
    };
  }

  writesText(): string | null {
    const unsent = this.unsent();
    return unsent.writes.length === 0 ? null : JSON.stringify(unsent);
  }

  documentsText(maxBytes: number): string {
    const state: SavedCache = { ...this.save(), writes: [], batches: [] };
    const lengths = state.documents.map((document) => utf8Length(JSON.stringify(document)));
    const empty = utf8Length(JSON.stringify({ ...state, documents: [] }));
    state.documents = state.documents.slice(newestThatFit(lengths, Math.max(0, maxBytes - empty)));
    return JSON.stringify(state);
  }

  restore(saved: unknown): void {
    this.clear();
    if (!isObject(saved)) return;
    for (const entry of list(saved.documents)) {
      const found = docOf(entry);
      if (found) this.documents.set(found[0], found[1]);
    }
    for (const entry of list(saved.namedQueries)) {
      if (isObject(entry) && typeof entry.name === "string" && typeof entry.parent === "string" && isObject(entry.query)) {
        this.saveNamedQuery({
          name: entry.name,
          parent: entry.parent,
          query: entry.query,
          limitToLast: entry.limitToLast === true,
          readTime: typeof entry.readTime === "string" ? entry.readTime : null,
        });
      }
    }
    for (const entry of list(saved.bundles)) {
      if (isObject(entry) && typeof entry.id === "string") {
        this.saveBundle({ id: entry.id, createTime: typeof entry.createTime === "string" ? entry.createTime : null });
      }
    }
    this.restoreWrites(saved);
  }

  restoreWrites(saved: unknown): void {
    if (!isObject(saved)) return;
    const batches = list(saved.batches);
    this.saved = list(saved.writes).flatMap((writes, index): Unsent[] =>
      Array.isArray(writes) && writes.every(isObject) ? [[writes, metaOf(batches[index])]] : [],
    );
  }

  trimmed(maxChars: number): string {
    const { writes, batches } = this.unsent();
    const extra = utf8Length(JSON.stringify({ writes, batches }));
    const state: SavedCache = JSON.parse(this.documentsText(Math.max(0, maxChars - extra)));
    return JSON.stringify({ ...state, writes, batches });
  }
}
