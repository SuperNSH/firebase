import { type AI, AgentPlatformBackend, AIError, AIErrorCode, AIModel, getAI } from "../ai";
import { type FirebaseApp, getApp } from "../core";

export * from "../ai";

export type VertexAI = AI;

export interface VertexAIOptions {
  location?: string;
  useLimitedUseAppCheckTokens?: boolean;
}

export const VERTEX_TYPE = "vertexAI";

const DEFAULT_LOCATION = "us-central1";

export function getVertexAI(app: FirebaseApp = getApp(), options: VertexAIOptions = {}): VertexAI {
  const { location, ...rest } = options;
  return getAI(app, { ...rest, backend: new AgentPlatformBackend(location || DEFAULT_LOCATION) });
}

export const VertexAIModel = AIModel;
export const VertexAIError = AIError;
export const VertexAIErrorCode = AIErrorCode;
export type VertexAIErrorCode = AIErrorCode;
