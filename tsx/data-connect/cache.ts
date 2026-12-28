import { platform, Storage } from "nsh";
import { log } from "../core/log";
import { cacheRoom, utf8Length } from "../core/saved";
import type { ServerResponse } from "./stream";
import { canonicalJson } from "./values";

export const CacheStorage = { persistent: "persistent", memory: "memory" } as const;
export type CacheStorage = (typeof CacheStorage)[keyof typeof CacheStorage];

export interface CacheSettings {
  storage?: CacheStorage;
  maxAgeMs?: number;
}

export const QueryFetchPolicy = {
  preferCache: "preferCache",
  cacheOnly: "cacheOnly",
  serverOnly: "serverOnly",
} as const;
export type QueryFetchPolicy = (typeof QueryFetchPolicy)[keyof typeof QueryFetchPolicy];

type Json = Record<string, unknown>;

interface Node {
  entity?: string;
  fields?: string[];
  scalars?: Json;
  objects?: Record<string, Node>;
  lists?: Record<string, Node[]>;
}

interface Tree {
  root: Node;
  ttlMs: number;
  cachedAt: number;
  accessedAt: number;
}

interface Entity {
  values: Json;
  queries: string[];
}

interface State {
  trees: Record<string, Tree>;
  entities: Record<string, Entity>;
}

const STORED_LIMIT = 512 * 1024;

const isObject = (value: unknown): value is Json => typeof value === "object" && value !== null && !Array.isArray(value);

const own = <T>(record: Record<string, T>, key: string): T | undefined =>
  Object.hasOwn(record, key) ? record[key] : undefined;

function entityPaths(extensions: Json | null): Map<string, string> {
  const paths = new Map<string, string>();
  const listed = extensions?.dataConnect;
  if (!Array.isArray(listed)) return paths;
  for (const item of listed as { path?: unknown; entityId?: unknown; entityIds?: unknown }[]) {
    if (!Array.isArray(item?.path)) continue;
    if (typeof item.entityId === "string") paths.set(JSON.stringify(item.path), item.entityId);
    if (!Array.isArray(item.entityIds)) continue;
    for (const [index, id] of item.entityIds.entries()) {
      if (typeof id === "string") paths.set(JSON.stringify([...item.path, index]), id);
    }
  }
  return paths;
}

class Dehydration {
  readonly impacted = new Set<string>();

  constructor(
    private readonly query: string,
    private readonly entities: Record<string, Entity>,
    private readonly paths: Map<string, string>,
  ) {}

  node(data: Json, path: (string | number)[] = []): Node {
    const scalars: Json = {};
    const objects: Record<string, Node> = {};
    const lists: Record<string, Node[]> = {};
    for (const [key, value] of Object.entries(data)) {
      if (isObject(value)) objects[key] = this.node(value, [...path, key]);
      else if (Array.isArray(value) && value.length > 0 && value.every(isObject)) {
        lists[key] = value.map((item, index) => this.node(item, [...path, key, index]));
      } else scalars[key] = value;
    }
    const id = this.paths.get(JSON.stringify(path));
    if (id === undefined) return { scalars, objects, lists };
    this.store(id, scalars);
    return { entity: id, fields: Object.keys(scalars), objects, lists };
  }

  private store(id: string, scalars: Json): void {
    const entity = own(this.entities, id) ?? { values: {}, queries: [] };
    const values = { ...entity.values, ...scalars };
    if (canonicalJson(values) !== canonicalJson(entity.values)) {
      for (const query of entity.queries) if (query !== this.query) this.impacted.add(query);
    }
    entity.values = values;
    if (!entity.queries.includes(this.query)) entity.queries.push(this.query);
    this.entities[id] = entity;
  }
}

function hydrate(node: Node, entities: Record<string, Entity>): Json {
  const values = node.entity === undefined ? {} : (own(entities, node.entity)?.values ?? {});
  const data: Json = { ...node.scalars };
  for (const field of node.fields ?? []) data[field] = values[field] ?? null;
  for (const [key, child] of Object.entries(node.objects ?? {})) data[key] = hydrate(child, entities);
  for (const [key, children] of Object.entries(node.lists ?? {})) {
    data[key] = children.map((child) => hydrate(child, entities));
  }
  return data;
}

function entitiesOf(node: Node): string[] {
  const children = [...Object.values(node.objects ?? {}), ...Object.values(node.lists ?? {}).flat()];
  return [...(node.entity === undefined ? [] : [node.entity]), ...children.flatMap(entitiesOf)];
}

function evictOldest(state: State, excess: number): boolean {
  const oldest = Object.entries(state.trees).sort(([, a], [, b]) => a.accessedAt - b.accessedAt);
  const gone = new Set<string>();
  let freed = 0;
  for (const [query, tree] of oldest) {
    if (freed >= excess) break;
    freed += utf8Length(JSON.stringify(tree)) + utf8Length(query);
    delete state.trees[query];
    gone.add(query);
  }
  const used = new Set(Object.values(state.trees).flatMap((tree) => entitiesOf(tree.root)));
  for (const [id, entity] of Object.entries(state.entities)) {
    if (used.has(id)) entity.queries = entity.queries.filter((query) => !gone.has(query));
    else delete state.entities[id];
  }
  return gone.size > 0;
}

export class QueryCache {
  private readonly states = new Map<string, Promise<State>>();
  private readonly persistent: boolean;
  private readonly maxAgeMs: number;

  constructor(
    settings: CacheSettings,
    private readonly scope: string,
  ) {
    const storage = settings.storage ?? (platform.os === "web" ? CacheStorage.memory : CacheStorage.persistent);
    this.persistent = storage === CacheStorage.persistent;
    this.maxAgeMs = settings.maxAgeMs ?? 0;
  }

  async read(user: string | null, query: string, allowStale: boolean): Promise<Json | null> {
    const state = await this.state(user);
    const tree = own(state.trees, query);
    if (!tree) return null;
    const now = Date.now();
    if (!allowStale && now - tree.cachedAt > tree.ttlMs) return null;
    tree.accessedAt = now;
    return hydrate(tree.root, state.entities);
  }

  async write(user: string | null, query: string, response: ServerResponse): Promise<string[]> {
    if (!isObject(response.data)) return [];
    const state = await this.state(user);
    const dehydration = new Dehydration(query, state.entities, entityPaths(response.extensions));
    const ttl = response.extensions?.ttl;
    const now = Date.now();
    state.trees[query] = {
      root: dehydration.node(response.data),
      ttlMs: typeof ttl === "number" ? ttl * 1000 : this.maxAgeMs,
      cachedAt: now,
      accessedAt: now,
    };
    if (this.persistent) await this.save(user, state);
    return [...dehydration.impacted];
  }

  private key(user: string | null): string {
    return `nsh.firebase.data-connect.${this.scope}.${user === null ? "anonymous" : `user.${user}`}`;
  }

  private state(user: string | null): Promise<State> {
    const key = this.key(user);
    const known = this.states.get(key);
    if (known) return known;
    const state = this.load(key);
    this.states.set(key, state);
    return state;
  }

  private async load(key: string): Promise<State> {
    const empty: State = { trees: {}, entities: {} };
    if (!this.persistent) return empty;
    try {
      const stored: unknown = JSON.parse((await Storage.getItem(key)) ?? "null");
      if (isObject(stored) && isObject(stored.trees) && isObject(stored.entities)) return stored as unknown as State;
    } catch {
      log("warn", "data-connect", "the stored cache could not be read; starting with an empty one");
    }
    return empty;
  }

  private async save(user: string | null, state: State): Promise<void> {
    const key = this.key(user);
    const own = `nsh.firebase.data-connect.${this.scope}.`;
    try {
      for (const known of await Storage.keys()) {
        if (known === key || !known.startsWith(own)) continue;
        const rest = known.slice(own.length);
        if (rest === "anonymous" || rest.startsWith("user.")) await Storage.removeItem(known);
      }
      const room = await cacheRoom(key, STORED_LIMIT);
      let text = JSON.stringify(state);
      while (utf8Length(text) > room && evictOldest(state, utf8Length(text) - room)) text = JSON.stringify(state);
      await Storage.setItem(key, text);
    } catch {
      log("warn", "data-connect", "the cache could not be stored");
    }
  }
}
