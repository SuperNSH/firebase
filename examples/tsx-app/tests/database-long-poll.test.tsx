import { describe, expect, test } from "nsh/test";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { Database, forceLongPolling, forceWebSockets, goOffline, onValue, ref, set } from "nsh-firebase/database";

interface Sent {
  r: number;
  a: string;
  b: { p?: string; d?: unknown };
}

const script = (packet: number, ...messages: object[]) => `pRTLPCB(${packet},${JSON.stringify(messages)});`;

function decoded(data: string): Sent {
  const binary = atob(data.replace(/-/g, "+").replace(/_/g, "/"));
  return JSON.parse(new TextDecoder().decode(Uint8Array.from(binary, (char) => char.charCodeAt(0)))).d;
}

function serve() {
  const urls: string[] = [];
  const sent: Sent[] = [];
  let packet = 1;
  let data = "";
  let left = 0;
  const answer = (url: string): Promise<string> => {
    if (url.includes("start=t")) {
      const hello = { t: "c", d: { t: "h", d: { ts: Date.now(), v: "5", h: "127.0.0.1:19000", s: "s" } } };
      return Promise.resolve(`pLPCommand('start','1','pw');${script(0, hello)}`);
    }
    const segment = /&ts0=(\d+)&d0=([^&]*)/.exec(url);
    if (!segment) return new Promise(() => {});
    if (left === 0) left = Number(segment[1]);
    data += segment[2];
    left -= 1;
    if (left > 0) return Promise.resolve("<!-- -->");
    const request = decoded(data);
    data = "";
    sent.push(request);
    const ok = { t: "d", d: { r: request.r, b: { s: "ok", d: {} } } };
    const pushed = { t: "d", d: { a: "d", b: { p: "todo", d: 5 } } };
    return Promise.resolve(request.a === "q" ? script(packet++, pushed, ok) : script(packet++, ok));
  };
  return { urls, sent, answer };
}

async function until(met: () => boolean, what: string): Promise<void> {
  for (let tries = 0; tries < 400; tries++) {
    if (met()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(`never happened: ${what}`);
}

describe("database long polling", () => {
  test("carries the same messages as the socket", async () => {
    const server = serve();
    const original = globalThis.fetch;
    globalThis.fetch = (async (url: string) => {
      server.urls.push(url);
      const text = await server.answer(url);
      return { status: 200, ok: true, headers: new Headers(), text: async () => text };
    }) as unknown as typeof fetch;
    forceLongPolling();
    try {
      const db = new Database(initializeApp(demoOptions(), "database-long-poll"));
      const seen: unknown[] = [];
      onValue(ref(db, "todo"), (snapshot) => seen.push(snapshot.val()));
      await until(() => seen.length > 0, "a value");
      expect(seen[0]).toBe(5);
      const long = "é".repeat(2_000);
      await set(ref(db, "todo"), long);
      expect(server.sent.find((request) => request.a === "p")?.b.d).toBe(long);
      goOffline(db);
      await until(() => server.urls.some((url) => url.includes("disconn=t")), "the goodbye");
      expect(server.urls[0].startsWith("http://127.0.0.1:19000/.lp?v=5&start=t&ser=")).toBe(true);
    } finally {
      forceWebSockets();
      globalThis.fetch = original;
    }
  });
});
