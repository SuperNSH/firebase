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
  };
  const report = () => options.listener(state.cache, state.status);
  const revoke = (): void => {
    state.stopped = true;
    state.status = "revoked";
    if (state.timer !== undefined) clearTimeout(state.timer);
    state.controller?.abort();
    report();
  };
  const connect = async (): Promise<void> => {
    if (state.cancelled || state.stopped) return;
    report();
    const controller = new AbortController();
    state.controller = controller;
    try {
      const response = await fetch(options.url(), {
        headers: { Accept: "text/event-stream" },
        signal: controller.signal,
      });
      if (state.cancelled || state.stopped) return;
      if (!response.ok || !response.body) {
        revoke();
        return;
      }
      state.attempts = 0;
      state.status = "live";
      report();
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      const parser = new FrameParser();
      for (;;) {
        const { done, value } = await reader.read();
        if (state.cancelled || state.stopped) return;
        if (done) break;
        const events = parser.feed(decoder.decode(value, { stream: true }));
        if (events.length === 0) continue;
        for (const event of events) {
          if (event.kind === "cancel" || event.kind === "auth-revoked") {
            revoke();
          } else if (event.kind !== "keep-alive") {
            state.cache = applyEvent(state.cache, event);
          }
        }
        if (state.stopped) return;
        report();
      }
    } catch {
    }
    lost();
  };
  const lost = (): void => {
    if (state.cancelled || state.stopped) return;
    state.attempts += 1;
    state.status = "reconnecting";
    report();
    state.timer = setTimeout(connect, reconnectDelayMs(state.attempts, policy));
  };
  connect();
  return {
    off(): void {
      state.cancelled = true;
      state.stopped = true;
      if (state.timer !== undefined) clearTimeout(state.timer);
      state.controller?.abort();
    },
  };
}
