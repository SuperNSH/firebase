import {
  AIErrorCode,
  type AIError,
  type Content,
  FirebaseAI,
  getAI,
  getGenerativeModel,
  getLiveGenerativeModel,
  getTemplateGenerativeModel,
  GoogleAIBackend,
  InferenceMode,
  JSONSchema,
  type LiveModelParams,
  type ModelParams,
  Schema,
  type StartChatParams,
  type StartTemplateChatParams,
  type TemplateRequest,
} from "nsh-firebase/ai";
import { demoOptions, type FirebaseOptions, FirebaseError, initializeApp } from "nsh-firebase/core";
import { getVertexAI, VERTEX_TYPE, VertexAIError, VertexAIErrorCode } from "nsh-firebase/vertexai";
import { liveScenarios } from "./live-scenarios";
import {
  type Backend,
  historyVectors,
  refusalVectors,
  requestVectors,
  type RequestVector,
  responseVectors,
  sseVectors,
} from "./vectors";

const app = initializeApp(demoOptions());

const aiOf = (backend: Backend, location?: string) =>
  backend === "googleAI" ? FirebaseAI.googleAI({ app }) : FirebaseAI.agentPlatform({ app, location });

const gemini = (params: Partial<ModelParams> = {}, backend: Backend = "googleAI") =>
  getGenerativeModel(aiOf(backend), { model: "gemini-x", ...params });

async function failureOf(work: () => unknown): Promise<AIError | null> {
  try {
    await work();
    return null;
  } catch (error) {
    return error as AIError;
  }
}

async function codeOf(work: () => unknown): Promise<string | null> {
  const error = await failureOf(work);
  if (error === null) return null;
  return error instanceof FirebaseError ? error.code : String(error);
}

function shortOf(contents: Content[]): string[] {
  return contents.map(({ role, parts }) => `${role}:${parts.map((part) => ("text" in part ? part.text : part.type)).join(",")}`);
}

async function make({ backend, location, call, params, chat, request }: RequestVector): Promise<unknown> {
  const ai = aiOf(backend, location);
  const model = () => getGenerativeModel(ai, params as ModelParams);
  const template = getTemplateGenerativeModel(ai);
  switch (call) {
    case "generateContent":
      return model().generateContent(request as string);
    case "countTokens":
      return model().countTokens(request as string);
    case "chat":
      return model().startChat(chat as StartChatParams).sendMessage(request as string);
    case "template":
      return template.generateContent(request as TemplateRequest);
    case "templateChat":
      return template.startChat(chat as StartTemplateChatParams).sendMessage(request as string);
  }
}

async function streamed(open: ReturnType<ReturnType<typeof gemini>["generateContentStream"]>) {
  const { stream, response } = await open;
  const texts: string[] = [];
  const code = await codeOf(async () => {
    for await (const chunk of stream) texts.push(chunk.text());
  });
  return { texts, code, response };
}

const weather = {
  name: "weather",
  description: "the weather",
  functionReference: async ({ city }: { city: string }) => ({ city, warm: true }),
};
const answer = { name: "answer", description: "the answer", functionReference: () => 42 };
const broken = {
  name: "broken",
  description: "it breaks",
  functionReference: () => {
    throw new Error("broken function");
  },
};

export const scenarios: Record<string, () => Promise<unknown>> = {
  async "on-device"() {
    const only = gemini({ mode: InferenceMode.ONLY_ON_DEVICE });
    const preferred = gemini({ mode: InferenceMode.PREFER_ON_DEVICE, systemInstruction: "be brief" });
    const without = [await codeOf(() => only.generateContent("hi")), (await preferred.generateContent("hi")).response.text()];
    (globalThis as { LanguageModel?: unknown }).LanguageModel = {
      availability: async () => "available",
      create: async (options: { initialPrompts?: { content: string }[] }) => ({
        prompt: async (text: string) => `${options.initialPrompts?.[0]?.content ?? ""}|${text}`,
        destroy() {},
      }),
    };
    const streamed = await only.generateContentStream("hi");
    const chunks: string[] = [];
    for await (const chunk of streamed.stream) chunks.push(chunk.text());
    return [
      without,
      (await preferred.generateContent("hi")).response.text(),
      chunks,
      await codeOf(() => only.countTokens("hi")),
      await codeOf(() => only.startChat()),
    ];
  },
  ...liveScenarios(app, aiOf),

  requests: async () => {
    const failed: string[] = [];
    for (const vector of requestVectors) {
      const code = await codeOf(() => make(vector));
      if (code) failed.push(`${vector.name} ${code}`);
    }
    return failed;
  },

  refusals: async () => {
    const codes: (string | null)[] = [];
    for (const { params } of refusalVectors) codes.push(await codeOf(() => gemini(params).generateContent("hi")));
    return codes;
  },

  responses: async () => {
    const results: object[] = [];
    for (const { backend } of responseVectors) {
      let result: object = {};
      const error = await failureOf(async () => {
        const { response } = await gemini({}, backend).generateContent("hi");
        result = {
          text: response.text(),
          thoughtSummary: response.thoughtSummary() ?? null,
          functionCalls: (response.functionCalls() ?? []).map(({ name }) => name),
          inlineData: (response.inlineDataParts() ?? []).length,
        };
      });
      const { kind, status } = error?.customErrorData ?? {};
      results.push(error ? { code: error.code, kind, status } : result);
    }
    return results;
  },

  sse: async () => {
    const results: object[] = [];
    for (const { backend } of sseVectors) {
      const { texts, code, response } = await streamed(gemini({}, backend).generateContentStream("hi"));
      if (code) {
        results.push({ texts, code, whole: await codeOf(() => response) });
        continue;
      }
      const whole = await response;
      const blocked = await codeOf(() => whole.text());
      const parts = whole.candidates?.[0]?.content?.parts ?? [];
      results.push({
        texts,
        whole: blocked
          ? { code: blocked }
          : {
              text: whole.text(),
              totalTokenCount: whole.usageMetadata?.totalTokenCount ?? null,
              signatures: parts.flatMap(({ thoughtSignature }) => thoughtSignature ?? []),
            },
      });
    }
    return results;
  },

  streaming: async () => {
    const { stream, response } = await gemini().generateContentStream("hi");
    const first = await stream.next();
    const settled = response.then(() => "settled");
    const early = await Promise.race([settled, Promise.resolve("open")]);
    const whole = await response;
    return [first.value.text(), early, whole.text()];
  },

  unread: async () => {
    const { response } = await gemini().generateContentStream("hi");
    await new Promise((resolve) => setTimeout(resolve, 50));
    return codeOf(() => response);
  },

  history: async () => {
    const codes: (string | null)[] = [];
    for (const { history } of historyVectors) {
      codes.push(await codeOf(() => gemini().startChat({ history: history as Content[] })));
    }
    return codes;
  },

  chat: async () => {
    const history: Content[] = [];
    const chat = gemini().startChat({ history });
    const first = await chat.sendMessage("a");
    const failed = await codeOf(() => chat.sendMessage("b"));
    const [third, fourth] = await Promise.all([chat.sendMessage("c"), chat.sendMessage("d")]);
    return {
      texts: [first, third, fourth].map(({ response }) => response.text()),
      failed,
      history: shortOf(await chat.getHistory()),
      given: history,
    };
  },

  chatStream: async () => {
    const chat = gemini().startChat();
    const first = await streamed(chat.sendMessageStream("a"));
    const broken = await streamed(chat.sendMessageStream("b"));
    const blocked = await streamed(chat.sendMessageStream("c"));
    const last = await chat.sendMessageStream("d");
    const after = await chat.sendMessage("e");
    return {
      texts: first.texts,
      codes: [broken.code, blocked.code],
      last: (await last.response).text(),
      after: after.response.text(),
      history: shortOf(await chat.getHistory()),
    };
  },

  functions: async () => {
    const tools = [{ functionDeclarations: [weather, answer] }];
    const { response } = await gemini({ tools }).generateContent("hi");
    return response.text();
  },

  functionsInChat: async () => {
    const chat = gemini({ tools: [{ functionDeclarations: [weather] }] }).startChat();
    const { response } = await chat.sendMessage("hi");
    const stream = await streamed(chat.sendMessageStream("again"));
    return { text: response.text(), texts: stream.texts, history: shortOf(await chat.getHistory()) };
  },

  functionsInTemplateChat: async () => {
    const tools = [{ functionDeclarations: [{ ...weather, parameters: JSONSchema.object({ properties: {} }) }] }];
    const chat = getTemplateGenerativeModel(aiOf("googleAI")).startChat({
      templateId: "t1",
      templateVariables: {},
      tools,
    });
    const { response } = await chat.sendMessage("hi");
    return { text: response.text(), history: shortOf(await chat.getHistory()) };
  },

  functionsLeft: async () => {
    const declared = { functionDeclarations: [weather, { name: "manual", description: "by hand" }] };
    const { response } = await gemini({ tools: [declared] }).generateContent("hi");
    return response.functionCalls()?.map(({ name }) => name);
  },

  functionsEndless: async () => {
    const tools = [{ functionDeclarations: [weather] }];
    const model = getGenerativeModel(aiOf("googleAI"), { model: "gemini-x", tools }, { maxSequentialFunctionCalls: 2 });
    const { response } = await model.generateContent("hi");
    return response.functionCalls()?.length;
  },

  functionsStreamed: async () => {
    const tools = [{ functionDeclarations: [weather] }];
    const { response } = await gemini({ tools }).generateContentStream("hi");
    return (await response).functionCalls()?.length;
  },

  functionsBroken: async () => {
    const tools = [{ functionDeclarations: [broken] }];
    const chat = gemini({ tools }).startChat();
    return [
      await codeOf(() => gemini({ tools }).generateContent("hi")),
      await codeOf(() => chat.sendMessageStream("hi")),
      (await chat.getHistory()).length,
    ];
  },

  headers: async () => {
    const limited: unknown[] = [];
    app.setAuthTokenProvider(async () => "user-token");
    app.setAppCheckTokenProvider(async (request) => {
      limited.push(request.limitedUse);
      return "check-token";
    });
    const ai = getAI(app, { backend: new GoogleAIBackend(), useLimitedUseAppCheckTokens: true });
    await getGenerativeModel(ai, { model: "gemini-x" }).generateContent("hi");
    app.automaticDataCollectionEnabled = false;
    await gemini().generateContent("hi");
    return limited;
  },

  deadlines: async () => {
    const model = gemini();
    const controller = new AbortController();
    const aborted = codeOf(() => model.generateContent("hi", { signal: controller.signal }));
    const stopped = codeOf(() => model.generateContentStream("hi", { signal: controller.signal }));
    controller.abort();
    const { response } = await model.generateContentStream("hi", { timeout: 200 });
    return [
      await aborted,
      await stopped,
      await codeOf(() => response),
      await codeOf(() => model.generateContent("hi", { timeout: 200 })),
    ];
  },

  network: async () => {
    const elsewhere = { baseUrl: "https://elsewhere.example.test" };
    return [
      await codeOf(() => gemini().generateContent("hi")),
      await codeOf(() => gemini().generateContentStream("hi")),
      await codeOf(() => gemini().generateContent("hi", elsewhere)),
      await codeOf(() => gemini().generateContentStream("hi", elsewhere)),
    ];
  },

  arguments: async () => {
    const without = (name: keyof FirebaseOptions) => {
      const options = { ...demoOptions(), [name]: "x" };
      const other = initializeApp(options, `no-${name}`);
      other.options[name] = "" as never;
      return codeOf(() => getGenerativeModel(getAI(other), { model: "gemini-x" }));
    };
    return [
      await codeOf(() => getGenerativeModel(getAI(app), { model: "" })),
      await without("apiKey"),
      await without("projectId"),
      await without("appId"),
      await codeOf(() => gemini().generateContent([])),
      await codeOf(() =>
        gemini().generateContent([{ functionResponse: { name: "f", response: {} } }, "and a text"]),
      ),
    ];
  },

  schemas: async () => {
    const openApi = Schema.object({
      properties: {
        kind: Schema.enumString({ enum: ["a", "b"], nullable: true }),
        many: Schema.array({ items: Schema.integer() }),
        name: Schema.string({ description: "d" }),
        size: Schema.anyOf({ anyOf: [Schema.number(), Schema.boolean()] }),
      },
      optionalProperties: ["size"],
    });
    const json = JSONSchema.object({
      properties: {
        kind: JSONSchema.enumString({ enum: ["a"] }),
        many: JSONSchema.array({ items: JSONSchema.ref("#/$defs/x") }),
        name: JSONSchema.string({ nullable: true }),
        size: JSONSchema.anyOf([JSONSchema.number(), JSONSchema.boolean()]),
      },
      optionalProperties: ["size"],
    });
    const refused = [
      await codeOf(() => Schema.object({ properties: {}, optionalProperties: ["none"] }).toJSON()),
      await codeOf(() => JSONSchema.object({ properties: {}, optionalProperties: ["none"] })),
      await codeOf(() => Schema.anyOf({ anyOf: [] })),
      await codeOf(() => JSONSchema.anyOf([])),
    ];
    return { openApi, json, refused };
  },

  vertexai: async () => {
    const ai = getVertexAI(app);
    await getGenerativeModel(ai, { model: "gemini-x" }).generateContent("hi");
    await getGenerativeModel(getVertexAI(app, { location: "asia-east1" }), { model: "gemini-x" }).generateContent("hi");
    const error = await failureOf(() => getGenerativeModel(ai, { model: "" }));
    return {
      type: VERTEX_TYPE,
      location: ai.location,
      error: error instanceof VertexAIError && error.code === VertexAIErrorCode.NO_MODEL,
      codes: VertexAIErrorCode === AIErrorCode,
      live: await codeOf(() => getLiveGenerativeModel(ai, { model: "" } as LiveModelParams)),
    };
  },
};
