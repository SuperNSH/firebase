import { type FirebaseApp, getApp } from "../core";
import { AgentPlatformBackend, type Backend, GoogleAIBackend } from "./backend";
import { AIError, AIErrorCode } from "./error";
import { type ApiSettings, requireOptions } from "./request";

export interface AIOptions {
  backend?: Backend;
  useLimitedUseAppCheckTokens?: boolean;
}

export class AI {
  constructor(
    readonly app: FirebaseApp,
    readonly backend: Backend,
    readonly options: { useLimitedUseAppCheckTokens: boolean },
  ) {}

  get location(): string {
    return this.backend instanceof AgentPlatformBackend ? this.backend.location : "";
  }
}

export function getAI(app: FirebaseApp = getApp(), options: AIOptions = {}): AI {
  return new AI(app, options.backend ?? new GoogleAIBackend(), {
    useLimitedUseAppCheckTokens: options.useLimitedUseAppCheckTokens ?? false,
  });
}

export interface FirebaseAIOptions {
  app?: FirebaseApp;
  useLimitedUseAppCheckTokens?: boolean;
}

const googleAI = ({ app, ...options }: FirebaseAIOptions = {}): AI => getAI(app, options);

const agentPlatform = ({ app, location, ...options }: FirebaseAIOptions & { location?: string } = {}): AI =>
  getAI(app, { ...options, backend: new AgentPlatformBackend(location) });

export const FirebaseAI = { googleAI, agentPlatform, vertexAI: agentPlatform };

export function apiSettings(ai: AI): ApiSettings {
  requireOptions(ai.app);
  return { app: ai.app, backend: ai.backend, ...ai.options };
}

export abstract class AIModel {
  readonly model: string;
  protected readonly api: ApiSettings;

  protected constructor(ai: AI, modelName: string) {
    if (!modelName) throw new AIError(AIErrorCode.NO_MODEL, "a model name is required");
    this.api = apiSettings(ai);
    this.model = ai.backend.modelName(modelName);
  }
}
