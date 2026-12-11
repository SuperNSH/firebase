export interface NetworkEvent {
  id: string;
  method: string;
  url: string;
  host: string;
  path: string;
  status: number | null;
  startedAtMs: number;
  durationMs: number;
  ttfbMs: number | null;
  requestBytes: number | null;
  responseBytes: number | null;
  error: string | null;
  initiator: string | null;
}

export const NETWORK_INITIATOR = "firebase-fetch";

export function splitHostPath(url: string): { host: string; path: string } {
  const schemeEnd = url.indexOf("://");
  if (schemeEnd < 0) return { host: "", path: "" };
  const rest = url.slice(schemeEnd + 3);
  const authorityEnd = rest.search(/[/?#]/) < 0 ? rest.length : rest.search(/[/?#]/);
  const authority = rest.slice(0, authorityEnd);
  const host = authority.includes("@") ? authority.slice(authority.lastIndexOf("@") + 1) : authority;
  const tail = rest.slice(authorityEnd);
  const cut = tail.search(/[?#]/);
  if (tail === "" || cut === 0) return { host, path: "/" };
  return { host, path: cut < 0 ? tail : tail.slice(0, cut) };
}

export function isNetworkError(event: NetworkEvent): boolean {
  return event.error !== null || (event.status !== null && !(event.status >= 200 && event.status < 300));
}

const session = Date.now().toString(36);
let eventCount = 0;

export function nextEventId(): string {
  eventCount += 1;
  return `net-${session}-${eventCount}`;
}
