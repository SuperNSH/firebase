import { NETWORK_INITIATOR, nextEventId, splitHostPath, type NetworkEvent } from "./event";
import type { Monitor } from "./monitor";

export function instrumentFetch(
  monitor: Monitor,
  fetchImpl: typeof fetch = fetch,
): (input: string | URL | Request, init?: RequestInit) => Promise<Response> {
  return async (input, init) => {
    const url = input instanceof Request ? input.url : String(input);
    const method = (init?.method ?? (input instanceof Request ? input.method : "GET")).toUpperCase();
    const body = init?.body;
    const requestBytes =
      typeof body === "string"
        ? new TextEncoder().encode(body).byteLength
        : body instanceof Uint8Array || body instanceof DataView
          ? body.byteLength
          : null;

    const startedAtMs = Date.now();
    const start = performance.now();
    try {
      const response = await fetchImpl(input, init);
      const ttfbMs = performance.now() - start;
      const contentLength = response.headers.get("content-length");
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
        responseBytes: contentLength === null ? null : Number(contentLength) || null,
        error: null,
        initiator: NETWORK_INITIATOR,
      });
      return response;
    } catch (thrown) {
      const durationMs = performance.now() - start;
      monitor.record({
        id: nextEventId(),
        method,
        url,
        host: splitHostPath(url).host,
        path: splitHostPath(url).path,
        status: null,
        startedAtMs,
        durationMs,
        ttfbMs: null,
        requestBytes,
        responseBytes: null,
        error: thrown instanceof Error ? thrown.message : String(thrown),
        initiator: NETWORK_INITIATOR,
      });
      throw thrown;
    }
  };
}
