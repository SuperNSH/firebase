import { nextEventId, redactUrl, splitHostPath } from "../monitor";
import { Attributes, invalid } from "./attributes";
import type { Perfmon } from "./perfmon";
import { type HttpMetricRecord, httpMetricRecord } from "./records";
import { Run } from "./run";

const METHODS = ["CONNECT", "DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE"];

export class HttpMetric {
  readonly url: string;
  readonly method: string;
  private readonly run = new Run();
  private readonly attributes = new Attributes();
  private responseCode: number | null = null;
  private requestBytes: number | null = null;
  private responseBytes: number | null = null;
  private contentType: string | null = null;

  constructor(
    private readonly perfmon: Perfmon,
    url: string,
    method: string,
  ) {
    this.url = redactUrl(url);
    this.method = method.toUpperCase();
  }

  async start(): Promise<void> {
    const { url, method } = this;
    if (!METHODS.includes(method)) throw invalid("an HTTP metric needs an HTTP method");
    await this.run.begin(() => this.perfmon.nativeId("firebase.perf.startHttpMetric", { url, method }));
  }

  setHttpResponseCode(code: number | null): void {
    this.responseCode = code;
  }

  setRequestPayloadSize(bytes: number | null): void {
    this.requestBytes = bytes;
  }

  setResponsePayloadSize(bytes: number | null): void {
    this.responseBytes = bytes;
  }

  setResponseContentType(contentType: string | null): void {
    this.contentType = contentType;
  }

  putAttribute(name: string, value: string): void {
    this.attributes.put(name, value);
  }

  getAttribute(name: string): string | undefined {
    return this.attributes.get(name);
  }

  getAttributes(): Record<string, string> {
    return this.attributes.all();
  }

  removeAttribute(name: string): void {
    this.attributes.remove(name);
  }

  async stop(): Promise<void> {
    const ended = this.run.end();
    if (!ended) return;
    const { url, method, responseCode, requestBytes, responseBytes, contentType } = this;
    const { nativeId, startedAtMs, durationMs } = ended;
    const record: HttpMetricRecord = httpMetricRecord({
      id: nextEventId(),
      method,
      url,
      ...splitHostPath(url),
      status: responseCode,
      startedAtMs,
      durationMs,
      ttfbMs: null,
      requestBytes,
      responseBytes,
      error: null,
      initiator: null,
    });
    if (nativeId === null) return this.perfmon.deliver(record);
    this.perfmon.keep(record);
    const attributes = this.getAttributes();
    await this.perfmon.required("firebase.perf.stopHttpMetric", {
      id: nativeId,
      ...(responseCode === null ? {} : { responseCode }),
      ...(requestBytes === null ? {} : { requestBytes }),
      ...(responseBytes === null ? {} : { responseBytes }),
      ...(contentType === null ? {} : { contentType }),
      ...(Object.keys(attributes).length > 0 ? { attributes } : {}),
    });
  }
}
