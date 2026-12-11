import { platform } from "nsh";
import { bodyBytes, byteCount } from "../monitor/instrument";
import type { Perfmon } from "./perfmon";

type Fetch = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export function measureFetch(perfmon: Perfmon, fetchImpl: typeof fetch = fetch): Fetch {
  // why: the iOS SDK already measures NSURLSession, which NSH sends requests with.
  if (platform.os === "ios") return fetchImpl;
  return async (input, init) => {
    const url = input instanceof Request ? input.url : String(input);
    const method = init?.method ?? (input instanceof Request ? input.method : "GET");
    const metric = perfmon.httpMetric(url, method);
    metric.setRequestPayloadSize(bodyBytes(init?.body));
    const started = await metric.start().then(
      () => true,
      () => false,
    );
    try {
      const response = await fetchImpl(input, init);
      metric.setHttpResponseCode(response.status);
      metric.setResponsePayloadSize(byteCount(response.headers.get("content-length")));
      metric.setResponseContentType(response.headers.get("content-type"));
      return response;
    } finally {
      if (started) metric.stop().catch(() => {});
    }
  };
}
