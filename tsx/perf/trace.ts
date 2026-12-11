import { Attributes } from "./attributes";
import type { Perfmon } from "./perfmon";
import type { TraceRecord } from "./records";
import { Run } from "./run";

export class Trace {
  private readonly run = new Run();
  private readonly metrics = new Map<string, number>();
  private readonly attributes = new Attributes();
  private record: TraceRecord | null = null;

  constructor(
    private readonly perfmon: Perfmon,
    readonly name: string,
  ) {}

  async start(): Promise<void> {
    const { name } = this;
    await this.run.begin(() => this.perfmon.nativeId("firebase.perf.startTrace", { name }));
  }

  putMetric(name: string, value: number): void {
    this.metrics.set(name, value);
  }

  incrementMetric(name: string, by: number): void {
    this.metrics.set(name, this.getMetric(name) + by);
  }

  getMetric(name: string): number {
    return this.metrics.get(name) ?? 0;
  }

  getMetrics(): Record<string, number> {
    return Object.fromEntries(this.metrics);
  }

  removeMetric(name: string): void {
    this.metrics.delete(name);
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

  async stop(): Promise<TraceRecord> {
    const ended = this.run.end();
    if (!ended) return this.record as TraceRecord;
    const { nativeId, startedAtMs, durationMs } = ended;
    const metrics = this.getMetrics();
    const attributes = this.getAttributes();
    const record: TraceRecord = { type: "trace", name: this.name, startedAtMs, durationMs, metrics, attributes };
    this.record = record;
    if (nativeId === null) {
      await this.perfmon.deliver(record);
      return record;
    }
    this.perfmon.keep(record);
    const whole = Object.entries(metrics).map(([name, value]) => [name, Math.trunc(value)] as const);
    await this.perfmon.required("firebase.perf.stopTrace", {
      id: nativeId,
      ...(whole.length > 0 ? { metrics: Object.fromEntries(whole) } : {}),
      ...(Object.keys(attributes).length > 0 ? { attributes } : {}),
    });
    return record;
  }
}

export class ScreenTrace {
  private readonly run = new Run();

  constructor(
    private readonly perfmon: Perfmon,
    readonly name: string,
  ) {}

  async start(): Promise<void> {
    const { name } = this;
    await this.run.begin(async () => {
      const reply = await this.perfmon.required("firebase.perf.startScreenTrace", { name });
      return this.perfmon.idOf("firebase.perf.startScreenTrace", reply);
    });
  }

  async stop(): Promise<void> {
    const id = this.run.end()?.nativeId;
    if (id) await this.perfmon.required("firebase.perf.stopScreenTrace", { id });
  }
}
