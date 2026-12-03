import type { NetworkEvent } from "./event";

export interface MonitorFilter {
  host?: string;
  path?: string;
  minDurationMs?: number;
  status?: number;
}

function matches(event: NetworkEvent, filter: MonitorFilter): boolean {
  if (filter.host !== undefined && event.host !== filter.host) return false;
  if (filter.path !== undefined && !event.path.includes(filter.path)) return false;
  if (filter.minDurationMs !== undefined && event.durationMs < filter.minDurationMs) return false;
  if (filter.status !== undefined && event.status !== filter.status) return false;
  return true;
}

export function monitorRows(events: NetworkEvent[], filter: MonitorFilter = {}): NetworkEvent[] {
  return events
    .filter((event) => matches(event, filter))
    .sort(
      (a, b) =>
        b.durationMs - a.durationMs ||
        a.startedAtMs - b.startedAtMs ||
        (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
    );
}
