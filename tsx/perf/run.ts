import { invalid } from "./attributes";

export interface Ended {
  nativeId: string | null;
  startedAtMs: number;
  durationMs: number;
}

type Stage =
  | { kind: "new" | "starting" | "stopped" }
  | { kind: "running"; nativeId: string | null; startedAtMs: number; start: number };

export class Run {
  private stage: Stage = { kind: "new" };

  async begin(startNative: () => Promise<string | null>): Promise<void> {
    if (this.stage.kind !== "new") return;
    this.stage = { kind: "starting" };
    const startedAtMs = Date.now();
    const start = performance.now();
    try {
      const nativeId = await startNative();
      this.stage = { kind: "running", nativeId, startedAtMs, start };
    } catch (error) {
      this.stage = { kind: "new" };
      throw error;
    }
  }

  end(): Ended | null {
    const { stage } = this;
    if (stage.kind === "stopped") return null;
    if (stage.kind !== "running") throw invalid("stop needs a start that succeeded first");
    this.stage = { kind: "stopped" };
    const { nativeId, startedAtMs, start } = stage;
    return { nativeId, startedAtMs, durationMs: performance.now() - start };
  }
}
