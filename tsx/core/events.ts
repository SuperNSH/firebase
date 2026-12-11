import { log } from "./log";

type Listener = (payload: unknown) => void;

export class EventHub {
  private readonly listeners = new Map<string, Set<Listener>>();
  private queue: { event: string; payload: unknown }[] = [];

  constructor(private readonly limit: number) {}

  on(event: string, listener: Listener): () => void {
    const own: Listener = (payload) => listener(payload);
    let listeners = this.listeners.get(event);
    if (!listeners) {
      listeners = new Set();
      this.listeners.set(event, listeners);
    }
    listeners.add(own);
    if (this.isQueued(event)) queueMicrotask(() => this.replay(event));
    return () => {
      this.listeners.get(event)?.delete(own);
    };
  }

  dispatch(event: string, payload: unknown): void {
    if (this.hasListener(event) && !this.isQueued(event)) {
      this.deliver(event, payload);
      return;
    }
    this.queue.push({ event, payload });
    if (this.queue.length > this.limit) this.queue.shift();
  }

  private replay(event: string): void {
    while (this.hasListener(event)) {
      const index = this.queue.findIndex((entry) => entry.event === event);
      if (index < 0) return;
      const [entry] = this.queue.splice(index, 1);
      this.deliver(event, entry.payload);
    }
  }

  private deliver(event: string, payload: unknown): void {
    for (const listener of [...(this.listeners.get(event) ?? [])]) {
      try {
        listener(payload);
      } catch {
        log("error", "firebase", `a listener of ${event} threw`);
      }
    }
  }

  private hasListener(event: string): boolean {
    return (this.listeners.get(event)?.size ?? 0) > 0;
  }

  private isQueued(event: string): boolean {
    return this.queue.some((entry) => entry.event === event);
  }
}
