import type { Json } from "./query";

export type SseEvent =
  | { kind: "put"; path: string; data: Json }
  | { kind: "patch"; path: string; data: Json }
  | { kind: "keep-alive" }
  | { kind: "cancel" }
  | { kind: "auth-revoked" };

export class FrameParser {
  private buffer = "";

  feed(chunk: string): SseEvent[] {
    this.buffer += chunk;
    const events: SseEvent[] = [];
    for (;;) {
      const end = frameEnd(this.buffer);
      if (end === null) break;
      const frame = this.buffer.slice(0, end + 1);
      this.buffer = this.buffer.slice(end + 1);
      const event = parseFrame(frame);
      if (event) events.push(event);
    }
    return events;
  }
}

function frameEnd(buffer: string): number | null {
  for (let at = 0; at + 1 < buffer.length; at++) {
    if (buffer[at] === "\n" && buffer[at + 1] === "\n") return at + 1;
    if (
      buffer[at] === "\r" &&
      buffer[at + 1] === "\n" &&
      buffer[at + 2] === "\r" &&
      buffer[at + 3] === "\n"
    ) {
      return at + 3;
    }
  }
  return null;
}

function parseFrame(frame: string): SseEvent | null {
  let name = "";
  let data = "";
  for (const raw of frame.split("\n")) {
    const line = raw.replace(/\r$/, "");
    if (line.startsWith(":")) continue;
    if (line.startsWith("event:")) {
      name = line.slice("event:".length).replace(/^ +/, "");
    } else if (line.startsWith("data:")) {
      if (data) data += "\n";
      data += line.slice("data:".length).replace(/^ +/, "");
    }
  }
  if (name === "put" || name === "patch") {
    let payload: unknown;
    try {
      payload = JSON.parse(data);
    } catch {
      return null;
    }
    const path = readString(payload, "path");
    if (path === undefined || !hasOwn(payload, "data")) return null;
    return {
      kind: name === "put" ? "put" : "patch",
      path,
      data: (payload as { data: Json }).data,
    };
  }
  if (name === "keep-alive") return { kind: "keep-alive" };
  if (name === "cancel") return { kind: "cancel" };
  if (name === "auth_revoked") return { kind: "auth-revoked" };
  return null;
}

function readString(payload: unknown, key: string): string | undefined {
  if (hasOwn(payload, key) && typeof (payload as Record<string, unknown>)[key] === "string") {
    return (payload as Record<string, string>)[key];
  }
  return undefined;
}

function hasOwn(payload: unknown, key: string): boolean {
  return typeof payload === "object" && payload !== null && Object.hasOwn(payload, key);
}

export function applyEvent(cache: Json | null, event: SseEvent): Json | null {
  if (event.kind === "put") return setAt(cache, event.path, event.data);
  if (event.kind === "patch") {
    if (event.data === null || typeof event.data !== "object" || Array.isArray(event.data)) {
      return cache;
    }
    let at = cache;
    for (const [key, value] of Object.entries(event.data)) {
      at = setAt(at, `${event.path}/${key}`, value);
    }
    return at;
  }
  return cache;
}

function setAt(cache: Json | null, path: string, value: Json): Json | null {
  const parts = path.split("/").filter((part) => part !== "");
  if (parts.length === 0) return value === null ? null : value;
  const root: Record<string, Json> =
    cache !== null && typeof cache === "object" && !Array.isArray(cache)
      ? { ...cache }
      : {};
  let at: Record<string, Json> = root;
  for (const part of parts.slice(0, -1)) {
    const next = { ...objectAt(at[part]) };
    at[part] = next;
    at = next;
  }
  const last = parts[parts.length - 1];
  if (value === null) {
    delete at[last];
  } else {
    at[last] = value;
  }
  return root;
}

function objectAt(value: Json): Record<string, Json> {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value
    : {};
}
