import { log } from "../core";
import { type AI, AIModel } from "./ai";
import { ChatSession } from "./chat";
import {
  assignContentType,
  type Content,
  formatNewContent,
  formatSystemInstruction,
  type MessageInput,
  wireContent,
} from "./content";
import { BackendType, InferenceMode, MediaResolution } from "./enums";
import { AIError, AIErrorCode } from "./error";
import { answerFunctionCalls } from "./functions";
import { deviceAnswer, deviceRoute, unsupported as unsupportedOnDevice } from "./on-device";
import { type ApiSettings, callModel, type ModelCall, streamModel, timeoutOf } from "./request";
import type {
  CountTokensRequest,
  GenerateContentRequest,
  GenerationConfig,
  ModelParams,
  RequestOptions,
  SafetySetting,
  SingleRequestOptions,
  StartChatParams,
  Tool,
  ToolConfig,
} from "./requests";
import {
  type CountTokensResponse,
  enhanceResponse,
  type GenerateContentResult,
  type GenerateContentStreamResult,
} from "./response";
import { readResponse, streamResult } from "./stream";

export async function generate(api: ApiSettings, call: ModelCall): Promise<GenerateContentResult> {
  return { response: enhanceResponse(readResponse(api, await callModel(api, call))) };
}

export async function generateStream(api: ApiSettings, call: ModelCall): Promise<GenerateContentStreamResult> {
  return streamResult(api, await streamModel(api, call));
}

function unsupported(message: string): AIError {
  return new AIError(AIErrorCode.UNSUPPORTED, message);
}

function checkConfig(config: GenerationConfig): void {
  if (config.thinkingConfig?.thinkingBudget !== undefined && config.thinkingConfig.thinkingLevel !== undefined) {
    throw unsupported("thinkingBudget and thinkingLevel cannot both be set");
  }
  if (config.responseSchema && config.responseJsonSchema) {
    throw unsupported("responseSchema and responseJsonSchema cannot both be set");
  }
  if (config.mediaResolution === MediaResolution.MEDIA_RESOLUTION_ULTRA_HIGH) {
    throw unsupported("MEDIA_RESOLUTION_ULTRA_HIGH is for single parts, not for a generationConfig");
  }
}

function roundTopK(config: GenerationConfig): GenerationConfig {
  if (config.topK === undefined || Number.isInteger(config.topK)) return config;
  log("warn", "firebase-ai", "topK was rounded: the Gemini Developer API takes a whole number");
  return { ...config, topK: Math.round(config.topK) };
}

function contentBody({ backend }: ApiSettings, request: GenerateContentRequest): object {
  const { contents, systemInstruction, generationConfig = {}, safetySettings = [] } = request;
  const isGoogleAI = backend.backendType === BackendType.GOOGLE_AI;
  checkConfig(generationConfig);
  if (isGoogleAI && safetySettings.some((setting) => setting.method)) {
    throw unsupported("the Gemini Developer API does not support the method of a safety setting");
  }
  const instruction = formatSystemInstruction(systemInstruction);
  return {
    ...request,
    contents: contents.map(wireContent),
    safetySettings,
    generationConfig: isGoogleAI ? roundTopK(generationConfig) : generationConfig,
    systemInstruction: instruction && wireContent(instruction),
  };
}

function formatRequest<R extends { contents: GenerateContentRequest["contents"] }>(
  request: R | MessageInput,
): R | { contents: Content[] } {
  if (typeof request === "string" || Array.isArray(request)) return { contents: [formatNewContent(request)] };
  return { ...request, contents: request.contents.map(assignContentType) };
}

async function* one<T>(item: T): AsyncGenerator<T> {
  yield item;
}

export class GenerativeModel extends AIModel {
  readonly generationConfig: GenerationConfig;
  readonly safetySettings: SafetySetting[];
  readonly tools: Tool[] | undefined;
  readonly toolConfig: ToolConfig | undefined;
  readonly systemInstruction: Content | undefined;
  readonly mode: InferenceMode | undefined;

  constructor(
    ai: AI,
    params: ModelParams,
    readonly requestOptions: RequestOptions = {},
  ) {
    super(ai, params.model);
    this.mode = params.mode;
    this.generationConfig = params.generationConfig ?? {};
    this.safetySettings = params.safetySettings ?? [];
    this.tools = params.tools;
    this.toolConfig = params.toolConfig;
    this.systemInstruction = formatSystemInstruction(params.systemInstruction);
  }

  async generateContent(
    request: GenerateContentRequest | MessageInput,
    options?: SingleRequestOptions,
  ): Promise<GenerateContentResult> {
    const full = this.requestOf(request);
    const merged = this.merged(options);
    const device = await this.onDevice(full, merged);
    if (device) return { response: device };
    return (await this.generateAnswering(full, merged)).result;
  }

  async generateContentStream(
    request: GenerateContentRequest | MessageInput,
    options?: SingleRequestOptions,
  ): Promise<GenerateContentStreamResult> {
    const full = this.requestOf(request);
    const merged = this.merged(options);
    const device = await this.onDevice(full, merged);
    if (device) return { stream: one(device), response: Promise.resolve(device) };
    return generateStream(this.api, this.call("streamGenerateContent", full, merged));
  }

  async countTokens(
    request: CountTokensRequest | MessageInput,
    options?: SingleRequestOptions,
  ): Promise<CountTokensResponse> {
    this.cloudOnly("countTokens");
    const { contents, systemInstruction, ...rest }: CountTokensRequest = formatRequest(request);
    const instruction = formatSystemInstruction(systemInstruction);
    const counted = {
      ...rest,
      contents: contents.map(wireContent),
      systemInstruction: instruction && wireContent(instruction),
    };
    const isGoogleAI = this.api.backend.backendType === BackendType.GOOGLE_AI;
    const response = await callModel(this.api, {
      resource: this.model,
      task: "countTokens",
      body: isGoogleAI ? { generateContentRequest: { model: this.model, ...counted } } : counted,
      options: this.merged(options),
    });
    return response as CountTokensResponse;
  }

  startChat(params: StartChatParams = {}): ChatSession {
    this.cloudOnly("a chat");
    const { history, ...own } = params;
    const base = { ...this.defaults(), ...own };
    return new ChatSession(this.model, params, this.requestOptions, {
      generate: (contents, options) => this.generateAnswering({ ...base, contents }, options),
      stream: async (contents, options) => {
        const request = { ...base, contents };
        const open = (more: Content[]) =>
          generateStream(
            this.api,
            this.call("streamGenerateContent", { ...request, contents: [...contents, ...more] }, options),
          );
        return answerFunctionCalls(await open([]), {
          tools: request.tools,
          options,
          responseOf: (result) => result.response,
          again: open,
        });
      },
    });
  }

  private defaults(): Omit<GenerateContentRequest, "contents"> {
    return {
      generationConfig: this.generationConfig,
      safetySettings: this.safetySettings,
      tools: this.tools,
      toolConfig: this.toolConfig,
      systemInstruction: this.systemInstruction,
    };
  }

  private requestOf(request: GenerateContentRequest | MessageInput): GenerateContentRequest {
    return { ...this.defaults(), ...formatRequest(request) };
  }

  private async onDevice(request: GenerateContentRequest, options: SingleRequestOptions) {
    const prompt = await deviceRoute(this.mode, () => contentBody(this.api, request));
    return prompt && enhanceResponse(await deviceAnswer(prompt, timeoutOf(options), options.signal));
  }

  private cloudOnly(what: string): void {
    if (this.mode === InferenceMode.ONLY_ON_DEVICE) throw unsupportedOnDevice(`${what} needs the model in the cloud`);
  }

  private merged(options: SingleRequestOptions | undefined): SingleRequestOptions {
    return { ...this.requestOptions, ...options };
  }

  private call(task: string, request: GenerateContentRequest, options: SingleRequestOptions): ModelCall {
    return { resource: this.model, task, body: contentBody(this.api, request), options };
  }

  private async generateAnswering(request: GenerateContentRequest, options: SingleRequestOptions) {
    const send = (more: Content[]) =>
      generate(
        this.api,
        this.call("generateContent", { ...request, contents: [...request.contents, ...more] }, options),
      );
    return answerFunctionCalls(await send([]), {
      tools: request.tools,
      options,
      responseOf: (result) => result.response,
      again: send,
    });
  }
}
