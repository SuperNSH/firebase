import { isNetworkError, type NetworkEvent, redactUrl } from "./event";

export const DEFAULT_CAPACITY = 500;

export type NetworkListener = (event: NetworkEvent) => void;

export interface MonitorOptions {
  capacity?: number;
}

export interface Aggregate {
  count: number;
  errorRate: number;
  p50Ms: number | null;
  p95Ms: number | null;
}

export function percentile(sorted: number[], q: number): number | null {
  if (sorted.length === 0) return null;
  const rank = Math.ceil(q * sorted.length);
  const index = Math.min(Math.max(rank, 1), sorted.length) - 1;
  return sorted[index];
}

export function aggregate(events: NetworkEvent[]): Aggregate {
  const count = events.length;
  if (count === 0) return { count: 0, errorRate: 0, p50Ms: null, p95Ms: null };
  const durations = events.map((event) => event.durationMs).sort((a, b) => a - b);
  const errors = events.filter(isNetworkError).length;
  return {
    count,
    errorRate: errors / count,
    p50Ms: percentile(durations, 0.5),
    p95Ms: percentile(durations, 0.95),
  };
}

export function aggregates(events: NetworkEvent[], by: (event: NetworkEvent) => string): Map<string, Aggregate> {
  const groups = new Map<string, NetworkEvent[]>();
  for (const event of events) {
    const key = by(event);
    const group = groups.get(key);
    if (group) group.push(event);
    else groups.set(key, [event]);
  }
  const out = new Map<string, Aggregate>();
  for (const key of [...groups.keys()].sort()) out.set(key, aggregate(groups.get(key)!));
  return out;
}

export const aggregatesByHost = (events: NetworkEvent[]) => aggregates(events, (event) => event.host);
export const aggregatesByPath = (events: NetworkEvent[]) => aggregates(events, (event) => event.path);

export class Monitor {
  readonly capacity: number;
  private readonly ring: NetworkEvent[] = [];
  private readonly byId = new Map<number, NetworkListener>();
  private nextId = 1;

  constructor(options?: MonitorOptions) {
    this.capacity = Math.max(1, options?.capacity ?? DEFAULT_CAPACITY);
  }

  record(recorded: NetworkEvent): void {
    const event = { ...recorded, url: redactUrl(recorded.url) };
    while (this.ring.length >= this.capacity) this.ring.shift();
    this.ring.push(event);
    for (const listener of [...this.byId.values()]) {
      try {
        listener(event);
      } catch (error) {
        console.error("a network monitor listener threw", error);
      }
    }
  }

  events(): NetworkEvent[] {
    return [...this.ring];
  }

  get length(): number {
    return this.ring.length;
  }

  subscribe(listener: NetworkListener): () => void {
    const id = this.nextId++;
    this.byId.set(id, listener);
    return () => this.byId.delete(id);
  }
}

export const sharedMonitor = new Monitor();
