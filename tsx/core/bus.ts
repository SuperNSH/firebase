export type Listener = (payload: unknown) => void;

export class EventBus {
  private readonly byEvent = new Map<string, Map<number, Listener>>();
  private nextId = 1;

  on(event: string, listener: Listener): () => void {
    const id = this.nextId++;
    let byId = this.byEvent.get(event);
    if (!byId) {
      byId = new Map();
      this.byEvent.set(event, byId);
    }
    byId.set(id, listener);
    return () => this.off(id);
  }

  off(id: number): void {
    for (const byId of this.byEvent.values()) byId.delete(id);
  }

  emit(event: string, payload: unknown): void {
    const snapshot = [...(this.byEvent.get(event)?.values() ?? [])];
    for (const listener of snapshot) listener(payload);
  }
}
