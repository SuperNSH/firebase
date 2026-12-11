export const DEFAULT_SESSION_TIMEOUT_MS = 1_800_000;

export interface SavedSession {
  id: number;
  lastEventMs: number;
}

export class Session {
  timeoutMs = DEFAULT_SESSION_TIMEOUT_MS;
  private current: SavedSession | null = null;
  private engagedMs = 0;
  private engagedSinceMs: number | null;

  constructor(nowMs: number) {
    this.engagedSinceMs = nowMs;
  }

  get saved(): SavedSession | null {
    return this.current;
  }

  restore(saved: SavedSession): void {
    this.current = saved;
  }

  id(nowMs: number): number | null {
    if (!this.current || nowMs - this.current.lastEventMs >= this.timeoutMs) return null;
    return this.current.id;
  }

  touch(nowMs: number): { sessionId: number; engagementMs: number } {
    let sessionId = this.id(nowMs);
    if (sessionId === null) {
      this.engagedMs = 0;
      if (this.engagedSinceMs !== null) this.engagedSinceMs = nowMs;
      sessionId = Math.max(1, Math.floor(nowMs / 1000));
    }
    this.current = { id: sessionId, lastEventMs: nowMs };
    const engaged = this.engagedMs + Math.max(0, nowMs - (this.engagedSinceMs ?? nowMs));
    this.engagedMs = 0;
    if (this.engagedSinceMs !== null) this.engagedSinceMs = nowMs;
    return { sessionId, engagementMs: Math.max(1, engaged) };
  }

  foreground(nowMs: number): void {
    this.engagedSinceMs ??= nowMs;
  }

  background(nowMs: number): void {
    if (this.engagedSinceMs === null) return;
    this.engagedMs += Math.max(0, nowMs - this.engagedSinceMs);
    this.engagedSinceMs = null;
  }
}
