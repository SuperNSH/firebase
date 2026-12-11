import type { Json } from "./query";
import { sha1Base64 } from "./sha1";

export type Path = readonly string[];

const MIN_NAME = "[MIN_NAME]";
const MAX_NAME = "[MAX_NAME]";
const INT = /^(0|-?[1-9]\d*)$/;
const INDEX = /^(0|[1-9]\d*)$/;

export function parsePath(path: string): Path {
  return path.split("/").filter((part) => part !== "");
}

export function joinPath(path: Path): string {
  return `/${path.join("/")}`;
}

export function startsWith(path: Path, prefix: Path): boolean {
  return prefix.length <= path.length && prefix.every((part, i) => path[i] === part);
}

export function overlaps(a: Path, b: Path): boolean {
  return startsWith(a, b) || startsWith(b, a);
}

function int32(key: string): number | null {
  if (!INT.test(key)) return null;
  const value = Number(key);
  return value >= -2147483648 && value <= 2147483647 ? value : null;
}

const compare = <T>(a: T, b: T): number => (a < b ? -1 : a > b ? 1 : 0);

export function compareNames(a: string, b: string): number {
  if (a === b) return 0;
  if (a === MIN_NAME || b === MAX_NAME) return -1;
  if (a === MAX_NAME || b === MIN_NAME) return 1;
  const [x, y] = [int32(a), int32(b)];
  if (x !== null && y !== null) return x - y;
  if (x !== null) return -1;
  if (y !== null) return 1;
  return compare(a, b);
}

function isDeferred(leaf: Json): leaf is { [key: string]: Json } {
  return typeof leaf === "object" && leaf !== null;
}

function sameLeaf(a: Json, b: Json): boolean {
  return a === b || (isDeferred(a) && isDeferred(b) && JSON.stringify(a) === JSON.stringify(b));
}

function doubleBits(value: number): string {
  const view = new DataView(new ArrayBuffer(8));
  view.setFloat64(0, value);
  return [0, 4].map((at) => view.getUint32(at).toString(16).padStart(8, "0")).join("");
}

function hashText(leaf: Json): string {
  return typeof leaf === "number" ? `number:${doubleBits(leaf)}` : `${typeof leaf}:${leaf}`;
}

export class Node {
  private hashed: string | null = null;

  constructor(
    readonly leaf: Json,
    readonly priority: Json,
    readonly children: ReadonlyMap<string, Node>,
  ) {}

  get isEmpty(): boolean {
    return this.leaf === null && this.children.size === 0;
  }

  child(key: string): Node {
    if (key === ".priority") return leafNode(this.priority);
    return this.children.get(key) ?? EMPTY;
  }

  at(path: Path): Node {
    return path.reduce<Node>((node, key) => node.child(key), this);
  }

  with(path: Path, node: Node): Node {
    if (path.length === 0) return node;
    const [key, ...rest] = path;
    return this.withChild(key, this.child(key).with(rest, node));
  }

  withPriority(priority: Json): Node {
    return this.isEmpty || sameLeaf(priority, this.priority) ? this : new Node(this.leaf, priority, this.children);
  }

  equals(other: Node): boolean {
    if (this === other) return true;
    if (!this.sameShell(other) || this.children.size !== other.children.size) return false;
    for (const [key, child] of this.children) {
      if (!other.child(key).equals(child)) return false;
    }
    return true;
  }

  sameShell(other: Node): boolean {
    return sameLeaf(this.leaf, other.leaf) && sameLeaf(this.priority, other.priority);
  }

  toJson(exported = false): Json {
    if (this.isEmpty) return null;
    const priority = exported && this.priority !== null ? { ".priority": this.priority } : null;
    if (this.leaf !== null) return priority ? { ".value": this.leaf, ...priority } : this.leaf;
    const keys = [...this.children.keys()].sort(compareNames);
    const json = (key: string) => this.child(key).toJson(exported);
    const last = Number(keys[keys.length - 1]);
    if (!exported && keys.every((key) => INDEX.test(key)) && last < 2 * keys.length) {
      return Array.from({ length: last + 1 }, (_, i) => json(String(i)));
    }
    const out: { [key: string]: Json } = {};
    for (const key of keys) out[key] = json(key);
    return priority ? { ...out, ...priority } : out;
  }

  hash(): string {
    return (this.hashed ??= this.computeHash());
  }

  resolve(existing: Node, now: number): Node {
    const priority = resolveLeaf(this.priority, existing.child(".priority"), now);
    if (this.leaf !== null) return new Node(resolveLeaf(this.leaf, existing, now), priority, NO_CHILDREN);
    const children = new Map<string, Node>();
    for (const [key, child] of this.children) children.set(key, child.resolve(existing.child(key), now));
    return new Node(null, priority, children);
  }

  private withChild(key: string, node: Node): Node {
    if (key === ".priority") return this.withPriority(node.leaf);
    if (node === this.children.get(key) || (node.isEmpty && !this.children.has(key))) return this;
    const children = new Map(this.children);
    if (node.isEmpty) children.delete(key);
    else children.set(key, node);
    return children.size === 0 ? EMPTY : new Node(null, this.priority, children);
  }

  private computeHash(): string {
    if (this.isEmpty) return "";
    let text = this.priority === null ? "" : `priority:${hashText(this.priority)}:`;
    if (this.leaf !== null) return sha1Base64(text + hashText(this.leaf));
    const entries = [...this.children].sort(
      (a, b) => compareNodes(a[1].child(".priority"), b[1].child(".priority")) || compareNames(a[0], b[0]),
    );
    for (const [key, child] of entries) text += `:${key}:${child.hash()}`;
    return sha1Base64(text);
  }
}

const NO_CHILDREN: ReadonlyMap<string, Node> = new Map();

export const EMPTY = new Node(null, null, NO_CHILDREN);

export const NAMES = { min: MIN_NAME, max: MAX_NAME };

function leafNode(leaf: Json): Node {
  return leaf === null ? EMPTY : new Node(leaf, null, NO_CHILDREN);
}

export function nodeFromJson(json: Json, priority: Json = null): Node {
  if (json === null) return EMPTY;
  if (typeof json !== "object") return new Node(json, priority, NO_CHILDREN);
  if (Array.isArray(json)) return branch(Object.entries(json), priority);
  const own = json[".priority"] ?? priority;
  const value = json[".value"];
  if (value !== undefined) return nodeFromJson(value, own);
  if (".sv" in json) return new Node({ ".sv": json[".sv"] }, own, NO_CHILDREN);
  return branch(Object.entries(json), own);
}

function branch(entries: [string, Json][], priority: Json): Node {
  const children = new Map<string, Node>();
  for (const [key, value] of entries) {
    const child = key.startsWith(".") ? EMPTY : nodeFromJson(value ?? null);
    if (!child.isEmpty) children.set(key, child);
  }
  return children.size === 0 ? EMPTY : new Node(null, priority, children);
}

function resolveLeaf(leaf: Json, existing: Node, now: number): Json {
  if (!isDeferred(leaf)) return leaf;
  const operation = leaf[".sv"];
  if (operation === "timestamp") return now;
  const delta = isDeferred(operation) ? operation.increment : null;
  if (typeof delta !== "number") return null;
  return typeof existing.leaf === "number" ? existing.leaf + delta : delta;
}

function rank(node: Node): number {
  if (node.isEmpty) return 0;
  if (node.leaf === null) return 5;
  return ["object", "boolean", "number", "string"].indexOf(typeof node.leaf) + 1;
}

export function compareNodes(a: Node, b: Node): number {
  const ranked = rank(a) - rank(b);
  if (ranked !== 0 || a.leaf === null || isDeferred(a.leaf)) return ranked;
  return compare(a.leaf as string, b.leaf as string);
}
