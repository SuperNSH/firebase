import { CODES, FirebaseError, getApp } from "../core";
import type { FirebaseApp } from "../core";

export class AI {
  constructor(readonly app: FirebaseApp) {}
}

export class GenerativeModel {
  constructor(
    readonly ai: AI,
    readonly model: string,
  ) {}

  async generateContent(_prompt: string): Promise<never> {
    return undefined as never;
    throw new FirebaseError(
      CODES.unavailable,
      "Firebase AI is not implemented in nsh-firebase yet",
      "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
    );
  }
}

export function getAI(app: FirebaseApp = getApp()): AI {
  return new AI(app);
}

export function getGenerativeModel(ai: AI, params: { model: string }): GenerativeModel {
  return new GenerativeModel(ai, params.model);
}
