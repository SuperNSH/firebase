import { CODES, FirebaseError, requestText } from "../core";
import type { DatabaseSocket } from "./link";

const POLL_TIMEOUT_MS = 70_000;
const DISCONNECT_TIMEOUT_MS = 5_000;
// why: the official SDK keeps a poll's address within 2048 characters.
const MAX_SEGMENT = 1_800;
const MAX_IN_FLIGHT = 2;

let forced = false;
let serial = 0;

export function forceTransport(longPolling: boolean): void {
  forced = longPolling;
}

export function longPollingForced(): boolean {
  return forced;
}

function base64Url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (let start = 0; start < bytes.length; start += 8_192) {
    binary += String.fromCharCode(...bytes.subarray(start, start + 8_192));
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export interface Reply {
  commands: string[][];
  packets: [number, unknown[]][];
}

function arrayEnd(text: string, start: number): number {
  let depth = 0;
  let quoted = false;
  for (let at = start; at < text.length; at += 1) {
    const char = text[at];
    if (quoted) {
      if (char === "\\") at += 1;
      else if (char === '"') quoted = false;
    } else if (char === '"') quoted = true;
    else if (char === "[" || char === "{") depth += 1;
    else if (char === "]" || char === "}") {
      depth -= 1;
      if (depth === 0) return at + 1;
    }
  }
  return -1;
}

export function parseReply(body: string): Reply {
  const reply: Reply = { commands: [], packets: [] };
  const marker = /pLPCommand\(([^)]*)\)|pRTLPCB\(\s*(\d+)\s*,\s*(?=\[)/g;
  for (let match = marker.exec(body); match; match = marker.exec(body)) {
    const [, words, number] = match;
    if (words !== undefined) {
      reply.commands.push(words.split(",").map((word) => word.trim().replace(/^['"]+|['"]+$/g, "")));
      continue;
    }
    const end = arrayEnd(body, marker.lastIndex);
    if (end < 0) break;
    try {
      reply.packets.push([Number(number), JSON.parse(body.slice(marker.lastIndex, end)) as unknown[]]);
    } catch {
      continue;
    }
    marker.lastIndex = end;
  }
  return reply;
}

async function get(url: string, timeoutMs: number, signal?: AbortSignal): Promise<string> {
  const { status, text } = await requestText(url, { method: "GET", headers: {}, timeoutMs, signal });
  if (status < 200 || status >= 300) throw new FirebaseError(CODES.network, `the long poll was answered ${status}`);
  return text;
}

class LongPoll implements DatabaseSocket {
  private session: string | null = null;
  private readonly ready: string[] = [];
  private readonly held = new Map<number, unknown[]>();
  private next = 0;
  private readonly segments: string[] = [];
  private segment = 0;
  private expected = 0;
  private parts = "";
  private inFlight = 0;
  private failure: unknown = null;
  private closed = false;
  private wake: () => void = () => {};
  private readonly abort = new AbortController();

  constructor(private readonly url: string) {
    const first = ++serial;
    this.poll(`${url}&start=t&ser=${first}&cb=${first}`);
  }

  async read(): Promise<string | null> {
    for (;;) {
      const message = this.ready.shift();
      if (message !== undefined) return message;
      if (this.failure !== null) throw this.failure;
      if (this.closed) return null;
      await new Promise<void>((resolve) => {
        this.wake = resolve;
      });
    }
  }

  async write(frame: string): Promise<void> {
    if (this.closed) return;
    if (this.expected === 0) {
      const count = Number(frame);
      if (Number.isInteger(count) && count > 0) this.expected = count;
      else this.message(frame);
    } else {
      this.parts += frame;
      this.expected -= 1;
      if (this.expected === 0) {
        this.message(this.parts);
        this.parts = "";
      }
    }
    this.pump();
  }

  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    this.abort.abort();
    this.wake();
    if (this.session === null) return;
    void get(`${this.session}&ser=${++serial}&dframe=t&disconn=t`, DISCONNECT_TIMEOUT_MS).catch(() => {});
  }

  private message(text: string): void {
    const encoded = base64Url(text);
    const total = Math.ceil(encoded.length / MAX_SEGMENT);
    for (let index = 0; index < total; index += 1) {
      const data = encoded.slice(index * MAX_SEGMENT, (index + 1) * MAX_SEGMENT);
      this.segments.push(`&seg0=${this.segment}&ts0=${total}&d0=${data}`);
      this.segment += 1;
    }
  }

  private pump(): void {
    if (this.closed || this.failure !== null || this.session === null) return;
    while (this.inFlight === 0 || (this.inFlight < MAX_IN_FLIGHT && this.segments.length > 0)) {
      this.poll(`${this.session}&ser=${++serial}${this.segments.shift() ?? ""}`);
    }
  }

  private poll(url: string): void {
    this.inFlight += 1;
    get(url, POLL_TIMEOUT_MS, this.abort.signal).then(
      (body) => {
        this.inFlight -= 1;
        this.take(parseReply(body));
        this.pump();
        this.wake();
      },
      (error) => {
        this.inFlight -= 1;
        if (!this.closed) this.failure ??= error;
        this.wake();
      },
    );
  }

  private take({ commands, packets }: Reply): void {
    let gone = false;
    for (const [name, id, password] of commands) {
      if (name === "start") this.session = `${this.url}&id=${id}&pw=${password}`;
      else if (name === "close") gone = true;
    }
    for (const [number, messages] of packets) if (number >= this.next) this.held.set(number, messages);
    for (let messages = this.held.get(this.next); messages; messages = this.held.get(this.next)) {
      this.held.delete(this.next);
      this.ready.push(...messages.map((message) => JSON.stringify(message)));
      this.next += 1;
    }
    if (gone || this.session === null) this.failure ??= new FirebaseError(CODES.network, "the server closed the long poll");
  }
}

export function openLongPoll(url: string): DatabaseSocket {
  return new LongPoll(url);
}
