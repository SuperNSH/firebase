import { FirebaseError, toFirebaseError } from "../core/error";
import { autoId } from "./auto-id";
import type { Firestore } from "./firestore";
import { errorForResponse, invalidResponse, isObject, UNAUTHENTICATED, UNAVAILABLE, type WireObject } from "./wire";

export const CHANNEL_PATH = "/google.firestore.v1.Firestore/Listen/channel";
const PROTOCOL_VERSION = "8";
const CLIENT_VERSION = "22";
const MIN_BACKOFF_MS = 1_000;
const MAX_BACKOFF_MS = 60_000;
const STALL_MS = 90_000;

export type ChannelArray = [number, unknown];

export class ChunkParser {
  private buffer = "";

  feed(text: string): ChannelArray[] {
    this.buffer += text;
    const arrays: ChannelArray[] = [];
    for (;;) {
      this.buffer = this.buffer.replace(/^\s+/, "");
      const newline = this.buffer.indexOf("\n");
      if (newline < 0) return arrays;
      const size = this.buffer.slice(0, newline);
      if (!/^\d+$/.test(size)) throw invalidResponse("the listen stream sent a chunk without a length");
      const start = newline + 1;
      const end = start + Number(size);
      if (this.buffer.length < end) return arrays;
      const chunk = this.buffer.slice(start, end);
      this.buffer = this.buffer.slice(end);
      let parsed: unknown;
      try {
        parsed = JSON.parse(chunk);
      } catch {
        throw invalidResponse("the listen stream sent a chunk that is not JSON");
      }
      if (!Array.isArray(parsed)) throw invalidResponse("the listen stream sent a chunk that is not an array");
      for (const item of parsed) {
        if (Array.isArray(item) && typeof item[0] === "number") arrays.push([item[0], item[1]]);
      }
    }
  }
}

export function forwardBody(messages: WireObject[], offset: number): string {
  const maps = messages.map((message, index) => `&req${index}___data__=${encodeURIComponent(JSON.stringify(message))}`);
  return `count=${messages.length}&ofs=${offset}${maps.join("")}`;
}

export interface ChannelHandler {
  message(message: WireObject): void;
  restarted(): void;
  failed(): void;
  resumeToken(id: number): string | null;
}

interface Session {
  sid: string;
  aid: number;
  rid: number;
  ofs: number;
  sent: Set<number>;
  forward: Promise<void>;
}

function randomRid(): number {
  return Math.floor(Math.random() * 90_000) + 10_000;
}

export class ListenChannel {
  private readonly targets = new Map<number, WireObject>();
  private session: Session | null = null;
  private closed = false;
  private attempts = 0;
  private forceRefresh = false;
  private controller: AbortController | null = null;
  private wake: (() => void) | null = null;

  constructor(
    private readonly firestore: Firestore,
    private readonly handler: ChannelHandler,
    private readonly streaming = true,
  ) {
    void Promise.resolve().then(() => this.run());
  }

  add(id: number, target: WireObject): void {
    this.targets.set(id, target);
    this.sync();
  }

  remove(id: number): void {
    this.targets.delete(id);
    this.sync();
  }

  forget(id: number): void {
    this.targets.delete(id);
    this.session?.sent.delete(id);
  }

  relisten(id: number): void {
    const session = this.session;
    const target = this.targets.get(id);
    if (!session || !target || !session.sent.has(id)) return;
    this.send(session, [this.removeMessage(id), this.addMessage(id, target)]);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.controller?.abort();
    this.wake?.();
    const session = this.session;
    this.session = null;
    if (session) void this.terminate(session);
  }

  private addMessage(id: number, target: WireObject): WireObject {
    const resumeToken = this.handler.resumeToken(id);
    return {
      database: this.firestore.databaseName,
      addTarget: { ...target, targetId: id, ...(resumeToken ? { resumeToken } : {}) },
    };
  }

  private removeMessage(id: number): WireObject {
    return { database: this.firestore.databaseName, removeTarget: id };
  }

  private sync(): void {
    const session = this.session;
    if (!session || this.closed) return;
    const messages: WireObject[] = [];
    for (const id of [...session.sent]) {
      if (this.targets.has(id)) continue;
      session.sent.delete(id);
      messages.push(this.removeMessage(id));
    }
    for (const [id, target] of this.targets) {
      if (session.sent.has(id)) continue;
      session.sent.add(id);
      messages.push(this.addMessage(id, target));
    }
    if (messages.length > 0) this.send(session, messages);
  }

  private send(session: Session, messages: WireObject[]): void {
    const offset = session.ofs;
    session.ofs += messages.length;
    session.forward = session.forward.then(async () => {
      if (this.session !== session) return;
      try {
        const url = this.url({ VER: PROTOCOL_VERSION, SID: session.sid, RID: String(session.rid++), AID: String(session.aid) });
        const response = await fetch(url, {
          method: "POST",
          headers: { "Content-Type": "application/x-www-form-urlencoded" },
          body: forwardBody(messages, offset),
        });
        await response.text();
        if (!response.ok && this.session === session) this.controller?.abort();
      } catch {
        if (this.session === session) this.controller?.abort();
      }
    });
  }

  private url(params: Record<string, string>): string {
    const base = this.firestore.restBase.replace(/\/+$/, "");
    const query = Object.entries({ database: this.firestore.databaseName, ...params, zx: autoId().slice(0, 12), t: "1" })
      .map(([name, value]) => `${name}=${encodeURIComponent(value)}`)
      .join("&");
    return `${base}${CHANNEL_PATH}?${query}`;
  }

  private async run(): Promise<void> {
    while (!this.closed) {
      try {
        const session = await this.handshake();
        if (this.closed) {
          void this.terminate(session);
          return;
        }
        this.session = session;
        this.sync();
        while (!this.closed && this.session === session) await this.poll(session);
      } catch (error) {
        if (this.closed) return;
        this.session = null;
        this.handler.restarted();
        this.handler.failed();
        if (toFirebaseError(error).code === UNAUTHENTICATED && !this.forceRefresh) {
          this.forceRefresh = true;
          continue;
        }
        this.attempts += 1;
        await this.sleep(Math.min(MIN_BACKOFF_MS * 2 ** Math.min(this.attempts - 1, 16), MAX_BACKOFF_MS));
      }
    }
  }

  private sleep(ms: number): Promise<void> {
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.wake = null;
        resolve();
      }, ms);
      this.wake = () => {
        clearTimeout(timer);
        this.wake = null;
        resolve();
      };
    });
  }

  private async handshake(): Promise<Session> {
    const ids = [...this.targets.keys()];
    const messages = ids.map((id) => this.addMessage(id, this.targets.get(id)!));
    const rid = randomRid();
    const headers = await this.firestore.listenHeaders(this.forceRefresh);
    this.forceRefresh = false;
    const controller = new AbortController();
    this.controller = controller;
    const url = this.url({ VER: PROTOCOL_VERSION, RID: String(rid), CVER: CLIENT_VERSION });
    const lines = Object.entries(headers)
      .map(([name, value]) => `${name}:${value}\r\n`)
      .join("");
    const response = await fetch(url, {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/x-www-form-urlencoded" },
      body: `headers=${encodeURIComponent(lines)}&${forwardBody(messages, 0)}`,
      signal: controller.signal,
    });
    const text = await response.text();
    if (!response.ok) throw errorForResponse(response.status, text);
    let sid: string | null = null;
    let aid = 0;
    const data: unknown[] = [];
    for (const [id, payload] of new ChunkParser().feed(text)) {
      aid = Math.max(aid, id);
      if (Array.isArray(payload) && payload[0] === "c" && typeof payload[1] === "string") sid = payload[1];
      else data.push(payload);
    }
    if (sid === null) throw invalidResponse("the listen channel answered without a session");
    const session: Session = { sid, aid, rid: rid + 1, ofs: messages.length, sent: new Set(ids), forward: Promise.resolve() };
    for (const payload of data) this.deliver(payload);
    return session;
  }

  private deliver(payload: unknown): void {
    if (!Array.isArray(payload)) return;
    if (payload[0] === "stop" || payload[0] === "close") {
      throw new FirebaseError(UNAVAILABLE, "the server closed the listen channel");
    }
    for (const message of payload) if (isObject(message)) this.handler.message(message);
  }

  private async poll(session: Session): Promise<void> {
    const controller = new AbortController();
    this.controller = controller;
    let stall: ReturnType<typeof setTimeout> | undefined;
    const heard = () => {
      clearTimeout(stall);
      stall = setTimeout(() => controller.abort(), STALL_MS);
    };
    heard();
    try {
      const url = this.url({
        VER: PROTOCOL_VERSION,
        RID: "rpc",
        SID: session.sid,
        AID: String(session.aid),
        CI: this.streaming ? "0" : "1",
        TYPE: "xmlhttp",
      });
      const response = await fetch(url, { signal: controller.signal });
      if (!response.ok) throw errorForResponse(response.status, await response.text());
      const parser = new ChunkParser();
      const consume = (text: string) => {
        for (const [id, payload] of parser.feed(text)) {
          if (id <= session.aid) continue;
          session.aid = id;
          this.attempts = 0;
          if (this.session === session) this.deliver(payload);
        }
      };
      if (!response.body) {
        consume(await response.text());
        return;
      }
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      for (;;) {
        const { done, value } = await reader.read();
        if (done || this.session !== session) return;
        heard();
        consume(decoder.decode(value, { stream: true }));
      }
    } finally {
      clearTimeout(stall);
    }
  }

  private async terminate(session: Session): Promise<void> {
    try {
      const url = this.url({ VER: PROTOCOL_VERSION, SID: session.sid, RID: String(session.rid++), TYPE: "terminate" });
      await (await fetch(url)).text();
    } catch {
      return;
    }
  }
}
