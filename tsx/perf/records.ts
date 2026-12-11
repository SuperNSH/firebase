import type { NetworkEvent } from "../monitor";

export interface TraceRecord {
  type: "trace";
  name: string;
  startedAtMs: number;
  durationMs: number;
  metrics: Record<string, number>;
  attributes: Record<string, string>;
}

export interface HttpMetricRecord {
  type: "http";
  id: string;
  method: string;
  url: string;
  host: string;
  path: string;
  status: number | null;
  startedAtMs: number;
  durationMs: number;
  ttfbMs: number | null;
  requestBytes: number | null;
  responseBytes: number | null;
  error: string | null;
  initiator: string | null;
}

export type PerfRecord = TraceRecord | HttpMetricRecord;

export function httpMetricRecord(event: NetworkEvent): HttpMetricRecord {
  return { type: "http", ...event };
}
