import type { DatabaseReference } from "./database";
import { type Node, parsePath } from "./node";
import { type Json, type QueryParams, sortedEntries } from "./query";

export type Priority = string | number | null;

export class DataSnapshot {
  constructor(
    readonly ref: DatabaseReference,
    private readonly node: Node,
    private readonly query: QueryParams = {},
  ) {}

  get key(): string | null {
    return this.ref.key;
  }

  get priority(): Priority {
    return this.node.priority as Priority;
  }

  get size(): number {
    return this.node.children.size;
  }

  get children(): DataSnapshot[] {
    return sortedEntries(this.query, this.node).map(([key, node]) => new DataSnapshot(this.ref.child(key), node));
  }

  exists(): boolean {
    return !this.node.isEmpty;
  }

  val(): Json {
    return this.node.toJson();
  }

  exportVal(): Json {
    return this.node.toJson(true);
  }

  toJSON(): Json {
    return this.exportVal();
  }

  child(path: string): DataSnapshot {
    return new DataSnapshot(this.ref.child(path), this.node.at(parsePath(path)));
  }

  hasChild(path: string): boolean {
    return !this.node.at(parsePath(path)).isEmpty;
  }

  hasChildren(): boolean {
    return this.size > 0;
  }

  forEach(action: (child: DataSnapshot) => boolean | void): boolean {
    return this.children.some((child) => action(child) === true);
  }
}
