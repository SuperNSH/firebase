import { signal, type Signal } from "nsh";
import { FirebaseError } from "../core/error";
import { log } from "../core/log";
import { storageError } from "./retry";
import type { StorageRef } from "./storage";
import { CANCELED, INVALID_ARGUMENT, type ObjectMetadata } from "./wire";

export const TaskEvent = { STATE_CHANGED: "state_changed" } as const;

export type TaskEvent = (typeof TaskEvent)[keyof typeof TaskEvent];

export const TaskState = {
  RUNNING: "running",
  PAUSED: "paused",
  SUCCESS: "success",
  CANCELED: "canceled",
  CANCELLED: "canceled",
  ERROR: "error",
} as const;

export type TaskState = (typeof TaskState)[keyof typeof TaskState];

export type UploadState = "paused" | "running" | "done" | "error";

export interface UploadProgress {
  bytesTransferred: number;
  totalBytes: number;
  state: UploadState;
}

export interface TaskSnapshot {
  bytesTransferred: number;
  totalBytes: number;
  state: TaskState;
  metadata: ObjectMetadata;
  ref: StorageRef;
  task: StorageTask;
  error?: FirebaseError;
}

export interface StorageObserver {
  next?: ((snapshot: TaskSnapshot) => unknown) | null;
  error?: ((error: FirebaseError) => unknown) | null;
  complete?: (() => unknown) | null;
}

export type Unsubscribe = () => void;

type NextOrObserver = StorageObserver | ((snapshot: TaskSnapshot) => unknown) | null;

export type Subscribe = (
  nextOrObserver?: NextOrObserver,
  error?: StorageObserver["error"],
  complete?: StorageObserver["complete"],
) => Unsubscribe;

const PROGRESS_STATES: Record<TaskState, UploadState> = {
  running: "running",
  paused: "paused",
  success: "done",
  canceled: "error",
  error: "error",
};

export abstract class StorageTask {
  readonly progress: Signal<UploadProgress>;
  readonly result: Promise<ObjectMetadata>;
  protected readonly ref: StorageRef;
  protected metadata: ObjectMetadata;
  private state: TaskState = "running";
  private bytesTransferred = 0;
  private totalBytes: number;
  private error: FirebaseError | undefined;
  private transferring = new AbortController();
  private readonly observers = new Set<StorageObserver>();
  private resolveResult!: (metadata: ObjectMetadata) => void;
  private rejectResult!: (error: FirebaseError) => void;

  constructor(ref: StorageRef, totalBytes: number) {
    this.ref = ref;
    this.totalBytes = totalBytes;
    this.metadata = { bucket: ref.bucket, fullPath: ref.fullPath, name: ref.name };
    this.progress = signal<UploadProgress>({ bytesTransferred: 0, totalBytes, state: "running" });
    this.result = new Promise((resolve, reject) => {
      this.resolveResult = resolve;
      this.rejectResult = reject;
    });
    this.result.catch(() => {});
  }

  get snapshot(): TaskSnapshot {
    return {
      bytesTransferred: this.bytesTransferred,
      totalBytes: this.totalBytes,
      state: this.state,
      metadata: this.metadata,
      ref: this.ref,
      task: this,
      ...(this.error ? { error: this.error } : {}),
    };
  }

  pause(): boolean {
    if (this.state !== "running") return false;
    this.state = "paused";
    this.transferring.abort();
    this.publish();
    return true;
  }

  resume(): boolean {
    if (this.state !== "paused") return false;
    this.state = "running";
    this.publish();
    this.start();
    return true;
  }

  cancel(): boolean {
    if (this.state !== "running" && this.state !== "paused") return false;
    this.transferring.abort();
    this.fail("canceled", new FirebaseError(CANCELED, "the transfer was canceled"));
    this.canceled();
    return true;
  }

  on(event: TaskEvent): Subscribe;
  on(event: TaskEvent, ...observer: Parameters<Subscribe>): Unsubscribe;
  on(event: TaskEvent, ...observer: Parameters<Subscribe>): Unsubscribe | Subscribe {
    if (event !== TaskEvent.STATE_CHANGED) {
      throw new FirebaseError(INVALID_ARGUMENT, "a task has one event, state_changed");
    }
    const subscribe: Subscribe = (nextOrObserver, error, complete) =>
      this.observe(typeof nextOrObserver === "object" && nextOrObserver ? nextOrObserver : { next: nextOrObserver, error, complete });
    return observer.some((part) => part) ? subscribe(...observer) : subscribe;
  }

  then<A = TaskSnapshot, B = never>(
    onFulfilled?: ((snapshot: TaskSnapshot) => A | PromiseLike<A>) | null,
    onRejected?: ((error: FirebaseError) => B | PromiseLike<B>) | null,
  ): Promise<A | B> {
    return this.result.then(() => this.snapshot).then(onFulfilled, onRejected);
  }

  catch<B>(onRejected: (error: FirebaseError) => B | PromiseLike<B>): Promise<TaskSnapshot | B> {
    return this.then(null, onRejected);
  }

  protected abstract transfer(signal: AbortSignal): Promise<ObjectMetadata>;

  protected canceled(): void {}

  protected start(): void {
    const transferring = new AbortController();
    this.transferring = transferring;
    if (this.state !== "running") return;
    void this.transfer(transferring.signal).then(
      (metadata) => {
        if (!transferring.signal.aborted) this.succeed(metadata);
      },
      (thrown) => {
        if (!transferring.signal.aborted) this.fail("error", storageError(thrown));
      },
    );
  }

  protected report(bytesTransferred: number, totalBytes: number): void {
    if (this.bytesTransferred === bytesTransferred && this.totalBytes === totalBytes) return;
    this.bytesTransferred = bytesTransferred;
    this.totalBytes = totalBytes;
    this.publish();
  }

  private succeed(metadata: ObjectMetadata): void {
    this.state = "success";
    this.metadata = metadata;
    this.bytesTransferred = this.totalBytes;
    this.publish();
    this.resolveResult(metadata);
  }

  private fail(state: "canceled" | "error", error: FirebaseError): void {
    this.state = state;
    this.error = error;
    this.publish();
    this.rejectResult(error);
  }

  private publish(): void {
    this.progress.set({
      bytesTransferred: this.bytesTransferred,
      totalBytes: this.totalBytes,
      state: PROGRESS_STATES[this.state],
    });
    for (const observer of [...this.observers]) this.notify(observer);
  }

  private observe(observer: StorageObserver): Unsubscribe {
    this.observers.add(observer);
    void Promise.resolve().then(() => {
      if (this.observers.has(observer)) this.notify(observer);
    });
    return () => {
      this.observers.delete(observer);
    };
  }

  private notify(observer: StorageObserver): void {
    try {
      if (this.state === "success") observer.complete?.();
      else if (this.error) observer.error?.(this.error);
      else observer.next?.(this.snapshot);
    } catch {
      log("error", "firebase", "an observer of a Cloud Storage task threw");
    }
  }
}
