import { CODES, FirebaseError, type FirebaseTier, knownCapabilities, nativeCall, nativeCallOr } from "../core";
import type { WireCalls } from "../core/wire.gen";
import { type NetworkEvent, redactUrl } from "../monitor";
import { HttpMetric } from "./metric";
import { httpMetricRecord, type PerfRecord } from "./records";
import { ScreenTrace, Trace } from "./trace";
import type { PerfTransport } from "./transport";

const RECORDS_CAPACITY = 500;

export const START_TRACE = "firebase.perf.startTrace";
export const STOP_TRACE = "firebase.perf.stopTrace";
export const RECORD_HTTP_METRIC = "firebase.perf.recordHttpMetric";

export interface PerfmonOptions {
  tier?: FirebaseTier;
  transport?: PerfTransport;
}

export type TraceHandle = Trace;

type PerfCall = Extract<keyof WireCalls, `firebase.perf.${string}`>;

export class Perfmon {
  private readonly kept: PerfRecord[] = [];

  constructor(private readonly options: PerfmonOptions = {}) {}

  trace(name: string): Trace {
    return new Trace(this, name);
  }

  async startTrace(name: string): Promise<Trace> {
    const trace = this.trace(name);
    await trace.start();
    return trace;
  }

  httpMetric(url: string, method: string): HttpMetric {
    return new HttpMetric(this, url, method);
  }

  screenTrace(name: string): ScreenTrace {
    return new ScreenTrace(this, name);
  }

  async startScreenTrace(name: string): Promise<ScreenTrace> {
    const trace = this.screenTrace(name);
    await trace.start();
    return trace;
  }

  async recordHttpMetric(recorded: NetworkEvent): Promise<void> {
    const event = { ...recorded, url: redactUrl(recorded.url) };
    const { url, method, status, startedAtMs, durationMs, requestBytes, responseBytes } = event;
    const reply = await this.native(RECORD_HTTP_METRIC, {
      url,
      method,
      ...(status === null ? {} : { status }),
      startedAtMs,
      durationMs,
      ...(requestBytes === null ? {} : { requestBytes }),
      ...(responseBytes === null ? {} : { responseBytes }),
    });
    const record = httpMetricRecord(event);
    if (reply.answered) this.keep(record);
    else await this.deliver(record);
  }

  async setPerformanceCollectionEnabled(enabled: boolean): Promise<void> {
    await this.required("firebase.perf.setCollectionEnabled", { enabled });
  }

  async isPerformanceCollectionEnabled(): Promise<boolean> {
    const reply = await this.required("firebase.perf.isCollectionEnabled", {});
    if (typeof reply?.enabled === "boolean") return reply.enabled;
    throw new FirebaseError(CODES.hostError, "firebase.perf.isCollectionEnabled answered without an enabled flag");
  }

  async setInstrumentationEnabled(enabled: boolean): Promise<void> {
    await this.required("firebase.perf.setInstrumentationEnabled", { enabled });
  }

  records(): PerfRecord[] {
    return [...this.kept];
  }

  async flush(): Promise<void> {
    await this.options.transport?.flush();
  }

  async nativeId<N extends PerfCall>(name: N, args: WireCalls[N]["args"]): Promise<string | null> {
    const reply = await this.native(name, args);
    return reply.answered ? this.idOf(name, reply.value) : null;
  }

  idOf(name: string, reply: unknown): string {
    const id = (reply as { id?: unknown } | null)?.id;
    if (typeof id === "string") return id;
    throw new FirebaseError(CODES.hostError, `${name} answered without a string id`);
  }

  async required<N extends PerfCall>(name: N, args: WireCalls[N]["args"]): Promise<WireCalls[N]["reply"]> {
    if (this.staysPure()) {
      throw new FirebaseError(CODES.unavailable, `${name} needs the Firebase Performance SDK`);
    }
    return nativeCall(name, args);
  }

  async deliver(record: PerfRecord): Promise<void> {
    this.keep(record);
    await this.options.transport?.send([record]);
  }

  keep(record: PerfRecord): void {
    while (this.kept.length >= RECORDS_CAPACITY) this.kept.shift();
    this.kept.push(record);
  }

  private async native<N extends PerfCall>(
    name: N,
    args: WireCalls[N]["args"],
  ): Promise<{ answered: false } | { answered: true; value: unknown }> {
    if (this.staysPure()) return { answered: false };
    let answered = true;
    const value = await nativeCallOr(name, args, async () => {
      answered = false;
      return null;
    });
    return answered ? { answered, value } : { answered: false };
  }

  private staysPure(): boolean {
    return this.options.tier?.kind === "pure" && !knownCapabilities()?.products.includes("perf");
  }
}

export function createPerfmon(options: PerfmonOptions = {}): Perfmon {
  return new Perfmon(options);
}
