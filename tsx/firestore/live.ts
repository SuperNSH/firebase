import { FirebaseError } from "../core/error";
import { ListenChannel } from "./channel";
import { LiveEngine, type Outcome, type Raised } from "./engine";
import type { Firestore } from "./firestore";
import type { LiveTarget } from "./matcher";
import { CANCELLED, type WireObject } from "./wire";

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

interface Held {
  resume: () => void;
  cancel: () => void;
}

function wireTarget(databaseName: string, target: LiveTarget): WireObject {
  if ("document" in target) return { documents: { documents: [`${databaseName}/documents/${target.document}`] } };
  const parent = target.parent === "" ? "" : `/${target.parent}`;
  return { query: { parent: `${databaseName}/documents${parent}`, structuredQuery: target.query } };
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
  private readonly outstanding = new Map<number, Promise<void>>();
  private held: Held[] = [];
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
    this.deliver(this.engine.listen(id, target, includeMetadataChanges));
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
    this.nextBatch += 1;
    const id = this.nextBatch;
    let settle: () => void = () => {};
    this.outstanding.set(
      id,
      new Promise<void>((resolve) => {
        settle = () => resolve();
      }),
    );
    try {
      this.deliver(this.engine.write(id, writes));
      void this.firestore.updateCache((cache) => cache.addPending(id, writes));
      let commitTime: string | null;
      try {
        if (!this.enabled) await this.hold();
        commitTime = await this.firestore.commit(writes);
      } catch (error) {
        this.deliver(this.engine.reject(id));
        if (!this.firestore.terminated) void this.firestore.updateCache((cache) => cache.removePending(id));
        throw error;
      }
      this.deliver(this.engine.acknowledge(id, commitTime));
      void this.firestore.updateCache((cache) => {
        cache.removePending(id);
        cache.acknowledge(writes, commitTime);
      });
    } finally {
      this.outstanding.delete(id);
      settle();
    }
  }

  private hold(): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      const cancel = () => reject(new FirebaseError(CANCELLED, "the Firestore instance was terminated"));
      this.held.push({ resume: () => resolve(), cancel });
    });
  }

  async waitForPendingWrites(): Promise<void> {
    this.firestore.assertRunning();
    await Promise.all([...this.outstanding.values()]);
  }

  async enableNetwork(): Promise<void> {
    this.firestore.assertRunning();
    if (this.enabled) return;
    this.enabled = true;
    this.deliver(this.engine.setOnline(true));
    const held = this.held;
    this.held = [];
    for (const { resume } of held) resume();
    if (this.listeners.size > 0) {
      const channel = this.connect();
      for (const [id, { target }] of this.listeners) channel.add(id, wireTarget(this.engine.databaseName, target));
    }
  }

  async disableNetwork(): Promise<void> {
    this.firestore.assertRunning();
    if (!this.enabled) return;
    this.enabled = false;
    this.disconnect();
    this.deliver(this.engine.setOnline(false));
  }

  terminate(): void {
    this.disconnect();
    this.listeners.clear();
    this.inSync.clear();
    const held = this.held;
    this.held = [];
    for (const { cancel } of held) cancel();
  }

  stats(): ListenStats {
    const sizes = this.engine.sizes();
    return {
      listeners: this.listeners.size,
      targets: sizes.targets,
      documents: sizes.documents,
      pendingWrites: this.outstanding.size,
      connected: this.channel !== null,
    };
  }

  private stop(id: number): void {
    if (!this.listeners.delete(id)) return;
    this.engine.unlisten(id);
    this.channel?.remove(id);
    if (this.listeners.size === 0) this.disconnect();
  }

  private connect(): ListenChannel {
    this.channel ??= new ListenChannel(this.firestore, {
      message: (message) => this.deliver(this.engine.watch(message)),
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
