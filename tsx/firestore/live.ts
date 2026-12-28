import { FirebaseError, toFirebaseError } from "../core/error";
import { log } from "../core/log";
import { newBatchMeta, type BatchMeta } from "./cache";
import { ListenChannel } from "./channel";
import { LiveEngine, type Outcome, type Raised } from "./engine";
import type { Firestore } from "./firestore";
import type { LiveTarget } from "./matcher";
import { applied, creates, incrementTargets, transactionClosed, transient } from "./queue";
import { ALREADY_EXISTS, CANCELLED, PERMISSION_DENIED, UNAVAILABLE, type WireObject } from "./wire";

const FIRST_DELAY_MS = 1_000;
const DELAY_FACTOR = 1.5;
const MAX_DELAY_MS = 60_000;

export interface ListenStats {
  listeners: number;
  targets: number;
  documents: number;
  pendingWrites: number;
  connected: boolean;
}

interface Listening {
  target: LiveTarget;
  next: (raised: Raised) => void;
  error: (error: FirebaseError) => void;
}

interface Queued {
  id: number;
  user: string | null;
  writes: WireObject[];
  meta: BatchMeta;
  resolve?: () => void;
  reject?: (error: FirebaseError) => void;
}

interface Waiter {
  ids: Set<number>;
  resolve: () => void;
  reject: (error: FirebaseError) => void;
}

function wireTarget(databaseName: string, target: LiveTarget): WireObject {
  if ("document" in target) return { documents: { documents: [`${databaseName}/documents/${target.document}`] } };
  const parent = target.parent === "" ? "" : `/${target.parent}`;
  return { query: { parent: `${databaseName}/documents${parent}`, structuredQuery: target.query } };
}

function terminated(): FirebaseError {
  return new FirebaseError(CANCELLED, "the Firestore instance was terminated");
}

function safely(call: () => void): void {
  try {
    call();
  } catch (error) {
    console.error("a Firestore listener threw", error);
  }
}

export class Live {
  readonly engine: LiveEngine;
  private readonly listeners = new Map<number, Listening>();
  private readonly inSync = new Set<() => void>();
  private queue: Queued[] = [];
  private waiters: Waiter[] = [];
  private pumping = false;
  private wake: (() => void) | null = null;
  private channel: ListenChannel | null = null;
  private nextTarget = 0;
  private nextBatch = 0;
  private enabled = true;

  constructor(private readonly firestore: Firestore) {
    this.engine = new LiveEngine(firestore.databaseName);
  }

  get networkEnabled(): boolean {
    return this.enabled;
  }

  listen(
    target: LiveTarget,
    includeMetadataChanges: boolean,
    next: (raised: Raised) => void,
    error: (error: FirebaseError) => void,
  ): () => void {
    this.firestore.assertRunning();
    this.nextTarget += 2;
    const id = this.nextTarget;
    this.listeners.set(id, { target, next, error });
    this.firestore.followUser();
    const seeded = this.firestore.loadedDocs(target);
    this.deliver(this.engine.listen(id, target, includeMetadataChanges, seeded));
    if (seeded === null) {
      void this.firestore.localCache().then(() => {
        if (this.listeners.has(id)) this.deliver(this.engine.seed(id, this.firestore.loadedDocs(target) ?? []));
      });
    }
    if (this.enabled && this.listeners.has(id)) this.connect().add(id, wireTarget(this.engine.databaseName, target));
    return () => this.stop(id);
  }

  onSnapshotsInSync(callback: () => void): () => void {
    this.firestore.assertRunning();
    const entry = () => callback();
    this.inSync.add(entry);
    void Promise.resolve().then(() => {
      if (this.inSync.has(entry)) safely(entry);
    });
    return () => void this.inSync.delete(entry);
  }

  async write(writes: WireObject[]): Promise<void> {
    this.firestore.assertRunning();
    if (writes.length === 0) return;
    this.firestore.followUser();
    this.nextBatch += 1;
    const id = this.nextBatch;
    const finished = new Promise<void>((resolve, reject) => {
      this.queue.push({ id, user: this.firestore.user, writes, meta: newBatchMeta(), resolve, reject });
    });
    this.deliver(this.engine.write(id, writes));
    void this.persist();
    this.pump();
    return finished;
  }

  adopt(): void {
    const cache = this.firestore.loadedCache;
    if (!cache) return;
    const unsent = cache.takeUnsent();
    this.claim();
    const user = this.firestore.user;
    const known = new Set(this.queue.map(({ meta }) => meta.key));
    const restored: Queued[] = unsent
      .filter(([, meta]) => !known.has(meta.key))
      .map(([writes, meta]) => ({ id: ++this.nextBatch, user, writes, meta }));
    if (restored.length > 0) {
      this.queue.unshift(...restored);
      this.mirror();
    }
    this.pump();
  }

  persist(): Promise<void> {
    if (this.queue.length === 0 && !this.firestore.loadedCache) return Promise.resolve();
    return this.firestore.localCache().then((cache) => {
      if (cache !== this.firestore.loadedCache) return this.persist();
      this.adopt();
      return this.record();
    });
  }

  cancelWaiters(): void {
    const waiters = this.waiters;
    this.waiters = [];
    const error = new FirebaseError(CANCELLED, "the user changed or the instance was terminated");
    for (const { reject } of waiters) reject(error);
  }

  userChanged(): void {
    const outcome = this.engine.changeUser();
    this.disconnect();
    this.deliver(outcome);
    this.mirror();
    this.reconnect();
    this.kick();
    void this.firestore.localCache().then(() => {
      this.adopt();
      this.mirror();
      this.pump();
    });
  }

  async waitForPendingWrites(): Promise<void> {
    this.firestore.assertRunning();
    this.firestore.followUser();
    await this.firestore.localCache();
    this.adopt();
    const ids = this.pendingIds();
    if (ids.size === 0) return;
    await new Promise<void>((resolve, reject) => {
      this.waiters.push({ ids, resolve, reject });
    });
  }

  async enableNetwork(): Promise<void> {
    this.firestore.assertRunning();
    if (this.enabled) return;
    this.enabled = true;
    this.deliver(this.engine.setOnline(true));
    this.reconnect();
    this.kick();
    this.pump();
  }

  async disableNetwork(): Promise<void> {
    this.firestore.assertRunning();
    if (!this.enabled) return;
    this.enabled = false;
    this.disconnect();
    this.deliver(this.engine.setOnline(false));
    this.kick();
  }

  terminate(): void {
    this.disconnect();
    this.listeners.clear();
    this.inSync.clear();
    this.cancelWaiters();
    const queue = this.queue;
    this.queue = [];
    for (const { reject } of queue) reject?.(terminated());
    this.kick();
  }

  stats(): ListenStats {
    const sizes = this.engine.sizes();
    return {
      listeners: this.listeners.size,
      targets: sizes.targets,
      documents: sizes.documents,
      pendingWrites: this.pendingIds().size,
      connected: this.channel !== null,
    };
  }

  private mine(): Queued[] {
    const user = this.firestore.user;
    return this.queue.filter((queued) => queued.user === user);
  }

  private claim(): void {
    const user = this.firestore.user;
    if (user === null) return;
    for (const queued of this.queue) queued.user ??= user;
  }

  private record(): Promise<void> {
    const cache = this.firestore.loadedCache;
    if (!cache) return Promise.resolve();
    cache.dropPending();
    for (const { id, writes, meta } of this.mine()) {
      cache.addPending(id, writes);
      cache.setMeta(id, meta);
    }
    return this.firestore.saveWrites();
  }

  private mirror(): void {
    this.claim();
    this.deliver(this.engine.replaceBatches(this.mine().map(({ id, writes }) => [id, writes])));
    void this.record();
  }

  private reconnect(): void {
    if (!this.enabled || this.listeners.size === 0) return;
    const channel = this.connect();
    for (const [id, { target }] of this.listeners) channel.add(id, wireTarget(this.engine.databaseName, target));
  }

  private pump(): void {
    if (this.pumping || this.queue.length === 0 || this.firestore.terminated) return;
    this.pumping = true;
    void this.drain();
  }

  private async drain(): Promise<void> {
    let delay = FIRST_DELAY_MS;
    try {
      while (!this.firestore.terminated && this.enabled) {
        await this.firestore.settleUser();
        await this.firestore.localCache();
        if (this.firestore.terminated || !this.enabled) break;
        this.adopt();
        this.claim();
        const user = this.firestore.user;
        const head = this.queue.find((queued) => queued.user === user);
        if (!head) break;
        try {
          const commitTime = await this.attempt(head);
          this.finish(head, commitTime);
          delay = FIRST_DELAY_MS;
        } catch (thrown) {
          if (this.firestore.terminated) break;
          const error = toFirebaseError(thrown);
          if (transient(error)) {
            await this.pause(delay);
            delay = Math.min(delay * DELAY_FACTOR, MAX_DELAY_MS);
          } else {
            this.finish(head, null, error);
            delay = FIRST_DELAY_MS;
          }
        }
      }
    } finally {
      this.pumping = false;
    }
  }

  private async attempt(queued: Queued): Promise<string | null> {
    const { writes, user, meta } = queued;
    const targets = incrementTargets(writes);
    const guarded = targets.length > 0;
    if (guarded && meta.transaction === null) {
      meta.transaction = await this.firestore.beginTransaction(user);
      meta.sent = false;
      try {
        meta.baseline = await this.firestore.updateTimes(targets, user);
      } catch (thrown) {
        if (toFirebaseError(thrown).code !== PERMISSION_DENIED) throw thrown;
        meta.baseline = null;
      }
      await this.record();
    }
    const sentBefore = meta.sent;
    if (!sentBefore && (guarded || creates(writes))) {
      meta.sent = true;
      await this.record();
    }
    try {
      return await this.firestore.commitAs(user, writes, meta.transaction);
    } catch (thrown) {
      const error = toFirebaseError(thrown);
      const closed = guarded && transactionClosed(error);
      if (!closed && !(sentBefore && error.code === ALREADY_EXISTS)) throw error;
      if (sentBefore) {
        let landed = !guarded;
        if (guarded && meta.baseline) {
          landed = applied(targets, meta.baseline, await this.firestore.updateTimes(targets, user));
        }
        if (landed) return null;
      }
      meta.transaction = null;
      meta.sent = false;
      meta.baseline = null;
      await this.record();
      throw new FirebaseError(UNAVAILABLE, "the write is sent again");
    }
  }

  private finish(queued: Queued, commitTime: string | null, error?: FirebaseError): void {
    const index = this.queue.indexOf(queued);
    if (index < 0) return;
    this.queue.splice(index, 1);
    const { id, writes, user, meta } = queued;
    if (user === this.firestore.user) {
      this.deliver(error ? this.engine.reject(id) : this.engine.acknowledge(id, commitTime));
      void this.record();
      void this.firestore.updateCache((cache) => {
        cache.removePending(id);
        if (!error) cache.acknowledge(writes, commitTime);
      });
    } else if (user !== null) {
      this.firestore.forgetUnsent(user, meta.key);
    }
    if (!error) queued.resolve?.();
    else if (queued.reject) queued.reject(error);
    else log("warn", "firestore", error.message);
    this.settle(id);
  }

  private pause(delay: number): Promise<void> {
    return new Promise((resolve) => {
      const done = () => {
        clearTimeout(timer);
        this.wake = null;
        resolve();
      };
      const timer = setTimeout(done, delay * (0.5 + Math.random()));
      this.wake = done;
    });
  }

  private kick(): void {
    this.wake?.();
  }

  private reached(): void {
    const outcome = this.engine.setUnreachable(false);
    if (!outcome) return;
    this.deliver(outcome);
    this.kick();
  }

  private unreachable(): void {
    const outcome = this.engine.setUnreachable(true);
    if (outcome) this.deliver(outcome);
  }

  private settle(id: number): void {
    this.waiters = this.waiters.filter(({ ids, resolve }) => {
      ids.delete(id);
      if (ids.size > 0) return true;
      resolve();
      return false;
    });
  }

  private pendingIds(): Set<number> {
    const user = this.firestore.user;
    return new Set(this.queue.filter((queued) => queued.user === user || queued.user === null).map(({ id }) => id));
  }

  private stop(id: number): void {
    if (!this.listeners.delete(id)) return;
    this.engine.unlisten(id);
    this.channel?.remove(id);
    if (this.listeners.size === 0) this.disconnect();
  }

  private connect(): ListenChannel {
    this.channel ??= new ListenChannel(this.firestore, {
      message: (message) => {
        this.reached();
        this.deliver(this.engine.watch(message));
      },
      failed: () => this.unreachable(),
      restarted: () => this.engine.restart(),
      resumeToken: (id) => this.engine.resumeToken(id),
    });
    return this.channel;
  }

  private disconnect(): void {
    this.channel?.close();
    this.channel = null;
  }

  private remember({ target }: Listening, raised: Raised): void {
    if (raised.fromCache) return;
    void this.firestore.updateCache((cache) => {
      for (const doc of raised.docs) if (!doc.pending) cache.remember(doc.path, doc);
      if ("document" in target && raised.docs.length === 0 && !raised.hasPendingWrites) cache.remember(target.document, null);
    });
  }

  private deliver(outcome: Outcome): void {
    for (const raised of outcome.raised) {
      const listening = this.listeners.get(raised.id);
      if (listening) this.remember(listening, raised);
      if (listening) safely(() => listening.next(raised));
    }
    for (const { id, code, message } of outcome.errors) {
      const listening = this.listeners.get(id);
      this.listeners.delete(id);
      this.channel?.forget(id);
      if (listening) safely(() => listening.error(new FirebaseError(code, message)));
    }
    if (this.listeners.size === 0 && outcome.errors.length > 0) this.disconnect();
    for (const id of outcome.relisten) this.channel?.relisten(id);
    if (outcome.raised.length > 0) for (const callback of [...this.inSync]) safely(callback);
  }
}
