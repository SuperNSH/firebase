import { BackendType } from "./enums";

const API_VERSION = "v1beta";
const DEFAULT_LOCATION = "global";
const SOCKET_SERVICE = `/ws/google.firebase.vertexai.${API_VERSION}`;

export abstract class Backend {
  protected constructor(readonly backendType: BackendType) {}

  abstract resourcePath(project: string): string;
  abstract modelName(model: string): string;
  abstract socketPath(): string;

  path(project: string): string {
    return `/${API_VERSION}/${this.resourcePath(project)}`;
  }
}

export class GoogleAIBackend extends Backend {
  constructor() {
    super(BackendType.GOOGLE_AI);
  }

  resourcePath(project: string): string {
    return `projects/${project}`;
  }

  modelName(model: string): string {
    return model.includes("/") ? model : `models/${model}`;
  }

  socketPath(): string {
    return `${SOCKET_SERVICE}.GenerativeService/BidiGenerateContent`;
  }
}

export class AgentPlatformBackend extends Backend {
  readonly location: string;

  constructor(location?: string) {
    super(BackendType.AGENT_PLATFORM);
    this.location = location || DEFAULT_LOCATION;
  }

  resourcePath(project: string): string {
    return `projects/${project}/locations/${this.location}`;
  }

  modelName(model: string): string {
    if (!model.includes("/")) return `publishers/google/models/${model}`;
    return model.startsWith("models/") ? `publishers/google/${model}` : model;
  }

  socketPath(): string {
    return `${SOCKET_SERVICE}.LlmBidiService/BidiGenerateContent/locations/${this.location}`;
  }
}

export { AgentPlatformBackend as VertexAIBackend };
