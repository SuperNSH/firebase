import { type AI, apiSettings } from "./ai";
import { TemplateChatSession } from "./chat";
import { type Content, formatSystemInstruction, type GenerativeContentBlob, wireContent } from "./content";
import { answerFunctionCalls } from "./functions";
import { generate, generateStream } from "./model";
import type { ApiSettings, ModelCall } from "./request";
import type {
  RequestOptions,
  SingleRequestOptions,
  StartTemplateChatParams,
  TemplateRequest,
  TemplateTool,
} from "./requests";
import type { GenerateContentResult, GenerateContentStreamResult } from "./response";

function wireInput(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(wireInput);
  if (typeof value !== "object" || value === null) return value;
  if ("inlineData" in value) {
    const { mimeType, data } = value.inlineData as GenerativeContentBlob;
    return { isInline: true, mimeType, contents: data };
  }
  return Object.fromEntries(Object.entries(value).map(([name, nested]) => [name, wireInput(nested)]));
}

function wireTool({ functionDeclarations = [] }: TemplateTool): object {
  const declared = functionDeclarations.filter(({ parameters }) => parameters !== undefined);
  return { templateFunctions: declared.map(({ name, parameters }) => ({ name, inputSchema: parameters })) };
}

export class TemplateGenerativeModel {
  private readonly api: ApiSettings;

  constructor(
    ai: AI,
    readonly requestOptions: RequestOptions = {},
  ) {
    this.api = apiSettings(ai);
  }

  async generateContent(request: TemplateRequest, options?: SingleRequestOptions): Promise<GenerateContentResult> {
    return generate(this.api, this.single("templateGenerateContent", request, options));
  }

  async generateContentStream(
    request: TemplateRequest,
    options?: SingleRequestOptions,
  ): Promise<GenerateContentStreamResult> {
    return generateStream(this.api, this.single("templateStreamGenerateContent", request, options));
  }

  startChat(params: StartTemplateChatParams): TemplateChatSession {
    const { templateId, templateVariables, history: _, tools, systemInstruction, ...rest } = params;
    const instruction = formatSystemInstruction(systemInstruction);
    const base = {
      ...rest,
      inputs: wireInput(templateVariables),
      tools: tools?.map(wireTool),
      systemInstruction: instruction && wireContent(instruction),
    };
    const call = (task: string, contents: Content[], options: SingleRequestOptions) => (more: Content[]) =>
      this.call(task, templateId, { ...base, history: [...contents, ...more].map(wireContent) }, options);
    return new TemplateChatSession(params, this.requestOptions, {
      generate: async (contents, options) => {
        const next = call("templateGenerateContent", contents, options);
        const send = (more: Content[]) => generate(this.api, next(more));
        return answerFunctionCalls(await send([]), {
          tools,
          options,
          responseOf: (result) => result.response,
          again: send,
        });
      },
      stream: async (contents, options) => {
        const next = call("templateStreamGenerateContent", contents, options);
        const open = (more: Content[]) => generateStream(this.api, next(more));
        return answerFunctionCalls(await open([]), {
          tools,
          options,
          responseOf: (result) => result.response,
          again: open,
        });
      },
    });
  }

  private single(task: string, request: TemplateRequest, options: SingleRequestOptions | undefined): ModelCall {
    const { templateId, templateVariables, toolConfig } = request;
    const body = { inputs: wireInput(templateVariables), toolConfig };
    return this.call(task, templateId, body, { ...this.requestOptions, ...options });
  }

  private call(task: string, templateId: string, body: object, options: SingleRequestOptions): ModelCall {
    return { resource: `templates/${templateId}`, task, body, options };
  }
}
