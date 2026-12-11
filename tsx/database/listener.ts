import { CODES, toFirebaseError } from "../core/error";
import { FrameParser, applyEvent } from "./sse";
import type { Json } from "./query";

export type ListenStatus = "connecting" | "live" | "reconnecting" | "revoked";

export type Listener = (value: Json | null, status: ListenStatus) => void;

export interface ListenHandle {
  off(): void;
}

export interface ReconnectPolicy {
  baseMs: number;
  capMs: number;
}

export const DEFAULT_POLICY: ReconnectPolicy = { baseMs: 1_000, capMs: 30_000 };

const STALL_MS = 75_000;
const MAX_RETRY_AFTER_MS = 3_600_000;
const REVOKING_STATUSES: readonly number[] = [400, 401, 403, 404];

function retryAfterMs(value: string | null): number {
  if (value === null) return 0;
  const seconds = Number(value);
  const ms = Number.isFinite(seconds) ? seconds * 1_000 : Date.parse(value) - Date.now();
  return ms > 0 ? Math.min(ms, MAX_RETRY_AFTER_MS) : 0;
}

export function reconnectDelayMs(attempt: number, policy: ReconnectPolicy = DEFAULT_POLICY): number {
  const shift = Math.min(attempt - 1, 31);
  return Math.min(policy.baseMs * 2 ** shift, policy.capMs);
}

export interface ListenOptions {
  url: () => string;
  listener: Listener;
  policy?: ReconnectPolicy;
}

export function startListen(options: ListenOptions): ListenHandle {
  const policy = options.policy ?? DEFAULT_POLICY;
  const state = {
    cancelled: false,
    stopped: false,
    attempts: 0,
    cache: null as Json | null,
    status: "connecting" as ListenStatus,
    controller: null as AbortController | null,
    timer: undefined as ReturnType<typeof setTimeout> | undefined,
    stall: undefined as ReturnType<typeof setTimeout> | undefined,
  };
  const closed = () => state.cancelled || state.stopped;
  const report = () => {
    try {
      options.listener(state.cache, state.status);
    } catch (error) {
      console.error("a database listener threw", error);
    }
  };
  const release = () => {
    clearTimeout(state.timer);
    clearTimeout(state.stall);
    state.controller?.abort();
  };
  const revoke = (): void => {
    state.stopped = true;
    state.status = "revoked";
    release();
    report();
  };
  const connect = async (): Promise<void> => {
    if (closed()) return;
    report();
    if (closed()) return;
    const controller = new AbortController();
    state.controller = controller;
    let over = false;
    const lost = (atLeastMs = 0): void => {
      if (over || closed()) return;
      over = true;
      clearTimeout(state.stall);
      state.attempts += 1;
      state.status = "reconnecting";
      report();
      if (closed()) return;
      const delay = Math.max(reconnectDelayMs(state.attempts, policy), atLeastMs);
      state.timer = setTimeout(() => void connect(), delay);
    };
    const heard = (): void => {
      clearTimeout(state.stall);
      state.stall = setTimeout(() => {
        lost();
        controller.abort();
      }, STALL_MS);
    };
    heard();
    try {
      const response = await fetch(options.url(), {
        headers: { Accept: "text/event-stream" },
        signal: controller.signal,
      });
      if (over || closed()) return;
      if (REVOKING_STATUSES.includes(response.status)) {
        revoke();
        return;
      }
      if (!response.ok || !response.body) {
        lost(retryAfterMs(response.headers.get("retry-after")));
        controller.abort();
        return;
      }
      state.attempts = 0;
      state.status = "live";
      heard();
      report();
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      const parser = new FrameParser();
      for (;;) {
        const { done, value } = await reader.read();
        if (over || closed()) return;
        if (done) break;
        heard();
        const events = parser.feed(decoder.decode(value, { stream: true }));
        if (events.length === 0) continue;
        for (const event of events) {
          if (event.kind === "cancel" || event.kind === "auth-revoked") {
            revoke();
            return;
          }
          if (event.kind !== "keep-alive") state.cache = applyEvent(state.cache, event);
        }
        report();
      }
    } catch (error) {
      if (!over && !closed() && toFirebaseError(error).code === CODES.accessDenied) {
        revoke();
        return;
      }
    }
    lost();
  };
  void connect();
  return {
    off(): void {
      state.cancelled = true;
      release();
    },
  };
}
