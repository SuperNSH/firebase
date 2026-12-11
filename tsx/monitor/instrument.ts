import { redact } from "../core/redact";
import { NETWORK_INITIATOR, nextEventId, splitHostPath, type NetworkEvent } from "./event";
import type { Monitor } from "./monitor";

export function bodyBytes(body: unknown): number | null {
  if (typeof body === "string") return new TextEncoder().encode(body).byteLength;
  return body instanceof Uint8Array || body instanceof DataView ? body.byteLength : null;
}

export function byteCount(header: string | null): number | null {
  return header !== null && /^\d+$/.test(header) ? Number(header) : null;
}

export function instrumentFetch(
  monitor: Monitor,
  fetchImpl: typeof fetch = fetch,
): (input: string | URL | Request, init?: RequestInit) => Promise<Response> {
  return async (input, init) => {
    const url = input instanceof Request ? input.url : String(input);
    const method = (init?.method ?? (input instanceof Request ? input.method : "GET")).toUpperCase();
    const requestBytes = bodyBytes(init?.body);

    const startedAtMs = Date.now();
    const start = performance.now();
    let response: Response;
    try {
      response = await fetchImpl(input, init);
    } catch (thrown) {
      monitor.record({
        id: nextEventId(),
        method,
        url,
        host: splitHostPath(url).host,
        path: splitHostPath(url).path,
        status: null,
        startedAtMs,
        durationMs: performance.now() - start,
        ttfbMs: null,
        requestBytes,
        responseBytes: null,
        error: redact(thrown instanceof Error ? thrown.message : String(thrown)),
        initiator: NETWORK_INITIATOR,
      });
      throw thrown;
    }
    const ttfbMs = performance.now() - start;
    monitor.record({
      id: nextEventId(),
      method,
      url,
      host: splitHostPath(url).host,
      path: splitHostPath(url).path,
      status: response.status,
      startedAtMs,
      durationMs: ttfbMs,
      ttfbMs,
      requestBytes,
      responseBytes: byteCount(response.headers.get("content-length")),
      error: null,
      initiator: NETWORK_INITIATOR,
    });
    return response;
  };
}
