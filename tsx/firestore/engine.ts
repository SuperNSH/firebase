import { arrange, comparator, matches, type LiveDoc, type LiveTarget } from "./matcher";
import { applyWrite, writePath } from "./mutation";
import { canonical, compareTimes } from "./order";
import { isObject, pathFromName, type WireObject } from "./wire";

export interface ViewDoc extends LiveDoc {
  pending: boolean;
}

export type LiveChangeType = "added" | "removed" | "modified";

export interface LiveChange {
  type: LiveChangeType;
  doc: ViewDoc;
  oldIndex: number;
  newIndex: number;
}

export interface Raised {
  id: number;
  docs: ViewDoc[];
  changes: LiveChange[];
  fromCache: boolean;
  hasPendingWrites: boolean;
}

export interface LiveError {
  id: number;
  code: string;
  message: string;
}

export interface Outcome {
  raised: Raised[];
  errors: LiveError[];
  relisten: number[];
}

export interface EngineSizes {
  targets: number;
  documents: number;
  batches: number;
}

interface TargetState {
  target: LiveTarget;
  includeMetadataChanges: boolean;
  current: boolean;
  resumeToken: string | null;
  members: Set<string>;
  incoming: Set<string> | null;
  view: ViewDoc[] | null;
  fromCache: boolean;
  hasPendingWrites: boolean;
  seeded: Map<string, LiveDoc> | null;
}

interface RemoteEntry {
  doc: LiveDoc | null;
  local: boolean;
  commitTime: string | null;
}

interface Batch {
  id: number;
  writes: { path: string; write: WireObject }[];
}

const GRPC_CODES = [
  "ok",
  "cancelled",
  "unknown",
  "invalid-argument",
  "deadline-exceeded",
  "not-found",
  "already-exists",
  "permission-denied",
  "resource-exhausted",
  "failed-precondition",
  "aborted",
  "out-of-range",
  "unimplemented",
  "internal",
  "unavailable",
  "data-loss",
  "unauthenticated",
];

export function codeForStatus(status: unknown): string {
  const name = GRPC_CODES[Number(status)];
  return `firestore/${name && name !== "ok" ? name : "unknown"}`;
}

function empty(): Outcome {
  return { raised: [], errors: [], relisten: [] };
}

function liveDoc(document: WireObject): LiveDoc {
  return {
    path: pathFromName(document.name).join("/"),
    fields: isObject(document.fields) ? document.fields : {},
    createTime: typeof document.createTime === "string" ? document.createTime : null,
    updateTime: typeof document.updateTime === "string" ? document.updateTime : null,
  };
}

function ids(value: unknown): number[] {
  return Array.isArray(value) ? value.map(Number).filter(Number.isInteger) : [];
}

function insertSorted(list: ViewDoc[], doc: ViewDoc, compare: (a: ViewDoc, b: ViewDoc) => number): number {
  let index = 0;
  while (index < list.length && compare(list[index]!, doc) < 0) index++;
  list.splice(index, 0, doc);
  return index;
}

function diff(
  previous: ViewDoc[],
  next: ViewDoc[],
  compare: (a: ViewDoc, b: ViewDoc) => number,
  includeMetadataChanges: boolean,
): LiveChange[] {
  const before = new Map(previous.map((doc) => [doc.path, doc]));
  const after = new Set(next.map((doc) => doc.path));
  const removed = previous.filter((doc) => !after.has(doc.path));
  const added = next.filter((doc) => !before.has(doc.path));
  const changed = next.filter((doc) => {
    const old = before.get(doc.path);
    if (!old) return false;
    if (canonical(old.fields) !== canonical(doc.fields)) return true;
    return includeMetadataChanges && old.pending !== doc.pending;
  });
  const tracker = [...previous];
  const position = (path: string) => tracker.findIndex((doc) => doc.path === path);
  const changes: LiveChange[] = [];
  for (const doc of removed) {
    const oldIndex = position(doc.path);
    tracker.splice(oldIndex, 1);
    changes.push({ type: "removed", doc, oldIndex, newIndex: -1 });
  }
  for (const doc of added) changes.push({ type: "added", doc, oldIndex: -1, newIndex: insertSorted(tracker, doc, compare) });
  for (const doc of changed) {
    const oldIndex = position(doc.path);
    tracker.splice(oldIndex, 1);
    changes.push({ type: "modified", doc, oldIndex, newIndex: insertSorted(tracker, doc, compare) });
  }
  return changes;
}

export class LiveEngine {
  private readonly targets = new Map<number, TargetState>();
  private readonly remote = new Map<string, RemoteEntry>();
  private batches: Batch[] = [];
  private online = true;
  private unreachable = false;

  constructor(readonly databaseName: string) {}

  listen(id: number, target: LiveTarget, includeMetadataChanges = false, seeded: LiveDoc[] | null = []): Outcome {
    this.targets.set(id, {
      target,
      includeMetadataChanges,
      current: false,
      resumeToken: null,
      members: new Set(),
      incoming: null,
      view: null,
      fromCache: true,
      hasPendingWrites: false,
      seeded: seeded && new Map(seeded.map((doc) => [doc.path, doc])),
    });
    return this.raise([id]);
  }

  seed(id: number, seeded: LiveDoc[]): Outcome {
    const state = this.targets.get(id);
    if (!state || state.seeded !== null) return empty();
    state.seeded = state.current ? new Map() : new Map(seeded.map((doc) => [doc.path, doc]));
    return this.raise([id]);
  }

  setUnreachable(unreachable: boolean): Outcome | null {
    if (this.unreachable === unreachable) return null;
    this.unreachable = unreachable;
    return this.raise();
  }

  changeUser(): Outcome {
    this.remote.clear();
    this.batches = [];
    for (const state of this.targets.values()) {
      state.current = false;
      state.resumeToken = null;
      state.members.clear();
      state.incoming = null;
      state.seeded = new Map();
    }
    return this.raise();
  }

  replaceBatches(batches: [number, WireObject[]][]): Outcome {
    this.batches = batches.map(([id, writes]) => ({ id, writes: writes.map((write) => ({ path: writePath(write), write })) }));
    return this.raise();
  }

  unlisten(id: number): Outcome {
    this.targets.delete(id);
    this.prune();
    return empty();
  }

  resumeToken(id: number): string | null {
    return this.targets.get(id)?.resumeToken ?? null;
  }

  sizes(): EngineSizes {
    return { targets: this.targets.size, documents: this.remote.size, batches: this.batches.length };
  }

  restart(): void {
    for (const state of this.targets.values()) state.current = false;
  }

  overlay(path: string, doc: LiveDoc | null): { doc: LiveDoc | null; pending: boolean } {
    let current = doc;
    let pending = false;
    for (const batch of this.batches) {
      for (const write of batch.writes) {
        if (write.path !== path) continue;
        current = applyWrite(current, write.write, path);
        pending = true;
      }
    }
    return { doc: current, pending };
  }

  writtenPaths(): string[] {
    return this.batches.flatMap((batch) => batch.writes.map(({ path }) => path));
  }

  setOnline(online: boolean): Outcome {
    this.online = online;
    if (!online) this.restart();
    return this.raise();
  }

  write(id: number, writes: WireObject[]): Outcome {
    this.batches.push({ id, writes: writes.map((write) => ({ path: writePath(write), write })) });
    return this.raise();
  }

  acknowledge(id: number, commitTime: string | null): Outcome {
    const batch = this.batches.find((known) => known.id === id);
    if (!batch) return empty();
    this.batches = this.batches.filter((known) => known !== batch);
    if (this.targets.size > 0) {
      for (const { path, write } of batch.writes) {
        const doc = applyWrite(this.remote.get(path)?.doc ?? null, write, path);
        if (doc && commitTime) doc.updateTime = commitTime;
        this.remote.set(path, { doc, local: true, commitTime });
      }
    }
    return this.raise();
  }

  reject(id: number): Outcome {
    this.batches = this.batches.filter((known) => known.id !== id);
    return this.raise();
  }

  watch(message: WireObject): Outcome {
    if (isObject(message.targetChange)) return this.targetChange(message.targetChange);
    const outcome = empty();
    if (isObject(message.documentChange)) this.documentChange(message.documentChange);
    else if (isObject(message.documentDelete)) this.documentGone(message.documentDelete, true);
    else if (isObject(message.documentRemove)) this.documentGone(message.documentRemove, false);
    else if (isObject(message.filter)) this.existenceFilter(message.filter, outcome);
    this.prune();
    return outcome;
  }

  private targetChange(change: WireObject): Outcome {
    const type = typeof change.targetChangeType === "string" ? change.targetChangeType : "NO_CHANGE";
    const listed = ids(change.targetIds);
    const known = listed.filter((id) => this.targets.has(id));
    const states = known.map((id) => this.targets.get(id)!);
    if (typeof change.resumeToken === "string") {
      for (const state of listed.length === 0 ? this.targets.values() : states) state.resumeToken = change.resumeToken;
    }
    if (type === "NO_CHANGE" && listed.length === 0 && typeof change.readTime === "string") {
      return this.snapshot(change.readTime);
    }
    if (type === "CURRENT") for (const state of states) state.current = true;
    if (type === "RESET") {
      for (const state of states) {
        state.incoming = new Set();
        state.current = false;
      }
    }
    const outcome = empty();
    if (type === "REMOVE" && isObject(change.cause)) {
      const message = typeof change.cause.message === "string" ? change.cause.message : "the server ended the listen";
      for (const id of known) {
        outcome.errors.push({ id, code: codeForStatus(change.cause.code), message });
        this.targets.delete(id);
      }
      this.prune();
    }
    return outcome;
  }

  private documentChange(change: WireObject): void {
    if (!isObject(change.document)) return;
    const doc = liveDoc(change.document);
    const entry = this.remote.get(doc.path);
    const known = entry?.local ? entry.commitTime : (entry?.doc?.updateTime ?? null);
    const stale = known !== null && doc.updateTime !== null && compareTimes(doc.updateTime, known) < 0;
    if (!stale) this.remote.set(doc.path, { doc, local: false, commitTime: null });
    for (const id of ids(change.targetIds)) this.member(id, doc.path, true);
    for (const id of ids(change.removedTargetIds)) this.member(id, doc.path, false);
  }

  private documentGone(change: WireObject, deleted: boolean): void {
    const path = pathFromName(change.document).join("/");
    const entry = this.remote.get(path);
    const readTime = typeof change.readTime === "string" ? change.readTime : null;
    const newer = entry?.local && entry.commitTime && (!readTime || compareTimes(readTime, entry.commitTime) < 0);
    if (deleted && !newer) this.remote.set(path, { doc: null, local: false, commitTime: null });
    for (const id of ids(change.removedTargetIds)) this.member(id, path, false);
  }

  private member(id: number, path: string, present: boolean): void {
    const state = this.targets.get(id);
    if (!state) return;
    if (present) {
      (state.incoming ?? state.members).add(path);
    } else {
      state.members.delete(path);
      state.incoming?.delete(path);
    }
  }

  private existenceFilter(filter: WireObject, outcome: Outcome): void {
    const id = Number(filter.targetId);
    const state = this.targets.get(id);
    if (!state) return;
    const count = Number(filter.count ?? 0);
    if ((state.incoming ?? state.members).size === count) return;
    state.incoming = new Set();
    state.current = false;
    state.resumeToken = null;
    outcome.relisten.push(id);
  }

  private snapshot(readTime: string): Outcome {
    for (const entry of this.remote.values()) {
      if (entry.local && (!entry.commitTime || compareTimes(entry.commitTime, readTime) <= 0)) entry.local = false;
    }
    for (const state of this.targets.values()) {
      if (!state.current) continue;
      state.seeded?.clear();
      if (state.incoming) {
        state.members = state.incoming;
        state.incoming = null;
      }
    }
    this.prune();
    return this.raise();
  }

  private prune(): void {
    if (this.targets.size === 0) {
      this.remote.clear();
      return;
    }
    const used = new Set<string>();
    for (const state of this.targets.values()) {
      for (const path of state.members) used.add(path);
      for (const path of state.incoming ?? []) used.add(path);
    }
    for (const [path, entry] of this.remote) {
      if (!entry.local && !used.has(path)) this.remote.delete(path);
    }
  }

  private viewDocs(state: TargetState): ViewDoc[] {
    const { target } = state;
    const candidates = new Set<string>();
    if ("document" in target) {
      candidates.add(target.document);
    } else {
      for (const path of state.members) candidates.add(path);
      for (const path of state.seeded?.keys() ?? []) candidates.add(path);
      for (const [path, entry] of this.remote) if (entry.local) candidates.add(path);
      for (const batch of this.batches) for (const { path } of batch.writes) candidates.add(path);
    }
    const docs: ViewDoc[] = [];
    for (const path of candidates) {
      const entry = this.remote.get(path);
      const known = entry && (entry.local || entry.doc === null || state.members.has(path));
      let doc = known ? entry.doc : (state.seeded?.get(path) ?? null);
      let pending = false;
      for (const batch of this.batches) {
        for (const write of batch.writes) {
          if (write.path !== path) continue;
          doc = applyWrite(doc, write.write, path);
          pending = true;
        }
      }
      if (doc && matches(target, doc, this.databaseName)) docs.push({ ...doc, pending });
    }
    return arrange(target, docs, this.databaseName);
  }

  private raise(only?: number[]): Outcome {
    const outcome = empty();
    for (const id of only ?? [...this.targets.keys()]) {
      const raised = this.raiseOne(id, this.targets.get(id)!);
      if (raised) outcome.raised.push(raised);
    }
    return outcome;
  }

  private raiseOne(id: number, state: TargetState): Raised | null {
    const docs = this.viewDocs(state);
    const fromCache = !(this.online && state.current);
    const hasPendingWrites = docs.some((doc) => doc.pending);
    const compare = comparator(state.target, this.databaseName);
    if (state.view === null) {
      if (fromCache && (state.seeded === null || (this.online && !this.unreachable))) return null;
      Object.assign(state, { view: docs, fromCache, hasPendingWrites });
      const changes = docs.map((doc, newIndex): LiveChange => ({ type: "added", doc, oldIndex: -1, newIndex }));
      return { id, docs, changes, fromCache, hasPendingWrites };
    }
    const changes = diff(state.view, docs, compare, state.includeMetadataChanges);
    const metadataChanged = fromCache !== state.fromCache || hasPendingWrites !== state.hasPendingWrites;
    Object.assign(state, { view: docs, fromCache, hasPendingWrites });
    if (changes.length === 0 && !(state.includeMetadataChanges && metadataChanged)) return null;
    return { id, docs, changes, fromCache, hasPendingWrites };
  }
}
