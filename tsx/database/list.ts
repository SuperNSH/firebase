import type { FirebaseError } from "../core";
import { onChildAdded, onChildChanged, onChildMoved, onChildRemoved, onValue, type Query, type Unsubscribe } from "./modular";
import type { DataSnapshot } from "./snapshot";

export interface FirebaseListOptions {
  query: Query;
  onChildAdded?(index: number, snapshot: DataSnapshot): void;
  onChildRemoved?(index: number, snapshot: DataSnapshot): void;
  onChildChanged?(index: number, snapshot: DataSnapshot): void;
  onChildMoved?(from: number, to: number, snapshot: DataSnapshot): void;
  onValue?(snapshot: DataSnapshot): void;
  onError?(error: FirebaseError): void;
}

export interface FirebaseSortedListOptions extends Omit<FirebaseListOptions, "onChildMoved"> {
  comparator(a: DataSnapshot, b: DataSnapshot): number;
}

abstract class LiveList {
  protected readonly items: DataSnapshot[] = [];
  private stops: Unsubscribe[] = [];
  private failed = false;

  constructor(private readonly onError: ((error: FirebaseError) => void) | undefined) {}

  get snapshots(): readonly DataSnapshot[] {
    return this.items;
  }

  get length(): number {
    return this.items.length;
  }

  at(index: number): DataSnapshot | undefined {
    return this.items[index];
  }

  clear(): void {
    for (const stop of this.stops) stop();
    this.stops = [];
  }

  protected follow(...stops: Unsubscribe[]): void {
    this.stops.push(...stops);
  }

  protected readonly fail = (error: FirebaseError): void => {
    if (this.failed) return;
    this.failed = true;
    this.onError?.(error);
  };

  protected indexOf(key: string | null): number {
    return this.items.findIndex((item) => item.key === key);
  }
}

export class FirebaseList extends LiveList {
  constructor(options: FirebaseListOptions) {
    super(options.onError);
    const { query } = options;
    this.follow(
      onChildAdded(
        query,
        (snapshot, previous) => {
          const index = this.indexOf(previous) + 1;
          this.items.splice(index, 0, snapshot);
          options.onChildAdded?.(index, snapshot);
        },
        this.fail,
      ),
      onChildRemoved(
        query,
        (snapshot) => {
          const index = this.indexOf(snapshot.key);
          this.items.splice(index, 1);
          options.onChildRemoved?.(index, snapshot);
        },
        this.fail,
      ),
      onChildMoved(
        query,
        (snapshot, previous) => {
          const from = this.indexOf(snapshot.key);
          this.items.splice(from, 1);
          const to = this.indexOf(previous) + 1;
          this.items.splice(to, 0, snapshot);
          options.onChildMoved?.(from, to, snapshot);
        },
        this.fail,
      ),
      onChildChanged(
        query,
        (snapshot) => {
          const index = this.indexOf(snapshot.key);
          this.items[index] = snapshot;
          options.onChildChanged?.(index, snapshot);
        },
        this.fail,
      ),
      onValue(query, (snapshot) => options.onValue?.(snapshot), this.fail),
    );
  }
}

export class FirebaseSortedList extends LiveList {
  constructor(options: FirebaseSortedListOptions) {
    super(options.onError);
    const { query, comparator } = options;
    this.follow(
      onChildAdded(
        query,
        (snapshot) => {
          this.items.push(snapshot);
          this.items.sort(comparator);
          options.onChildAdded?.(this.items.indexOf(snapshot), snapshot);
        },
        this.fail,
      ),
      onChildRemoved(
        query,
        (snapshot) => {
          const index = this.indexOf(snapshot.key);
          this.items.splice(index, 1);
          options.onChildRemoved?.(index, snapshot);
        },
        this.fail,
      ),
      onChildChanged(
        query,
        (snapshot) => {
          this.items[this.indexOf(snapshot.key)] = snapshot;
          this.items.sort(comparator);
          options.onChildChanged?.(this.items.indexOf(snapshot), snapshot);
        },
        this.fail,
      ),
      onValue(query, (snapshot) => options.onValue?.(snapshot), this.fail),
    );
  }
}
