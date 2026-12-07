import { CODES, FirebaseError, requestText } from "../core";
import type { FirebaseRequestInit } from "../core";
import type { PerfRecord } from "./records";

export interface PerfTransport {
  send(records: PerfRecord[]): Promise<void>;
  flush(): Promise<void>;
}

export class BatchingTransport implements PerfTransport {
  readonly capacity: number;
  private readonly queue: PerfRecord[] = [];

  constructor(
    private readonly inner: PerfTransport,
    maxBatch: number,
  ) {
    this.capacity = Math.max(1, maxBatch);
  }

  get queued(): number {
    return this.queue.length;
  }

  async send(records: PerfRecord[]): Promise<void> {
    this.queue.push(...records);
    if (this.queue.length >= this.capacity) await this.flush();
  }

  async flush(): Promise<void> {
    if (this.queue.length === 0) return;
    const batch = this.queue.splice(0, this.queue.length);
    await this.inner.send(batch);
  }
}

export class HttpLineTransport implements PerfTransport {
  constructor(private readonly url: string) {}

  async send(records: PerfRecord[]): Promise<void> {
    if (records.length === 0) return;
    const body = records.map((record) => JSON.stringify(record)).join("\n");
    const init: FirebaseRequestInit = {
      method: "POST",
      headers: { "content-type": "application/x-ndjson" },
      body,
    };
    const response = await requestText(this.url, init);
    if (!response.ok) {
      throw new FirebaseError(CODES.network, `the sink answered ${response.status}`);
    }
  }

  async flush(): Promise<void> {}
}
