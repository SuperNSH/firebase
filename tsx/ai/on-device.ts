import { FirebaseError, withDeadline } from "../core";
import { InferenceMode } from "./enums";
import { AIError, AIErrorCode } from "./error";
import type { GenerateContentResponse } from "./response";

export interface DevicePrompt {
  system: string | null;
  text: string;
  constraint: unknown;
}

interface Session {
  prompt(input: string, options: { responseConstraint?: unknown; signal?: AbortSignal }): Promise<string>;
  destroy(): void;
}

interface LanguageModel {
  availability(): Promise<string>;
  create(options: { initialPrompts?: { role: string; content: string }[]; signal?: AbortSignal }): Promise<Session>;
}

const ASK_TIMEOUT = 10_000;

function languageModel(): LanguageModel | undefined {
  return (globalThis as { LanguageModel?: LanguageModel }).LanguageModel;
}

export function unsupported(message: string): AIError {
  return new AIError(AIErrorCode.UNSUPPORTED, message);
}

async function availability(): Promise<string> {
  const model = languageModel();
  if (!model) return "unavailable";
  return withDeadline("the on-device model", ASK_TIMEOUT, undefined, () => model.availability()).catch(
    () => "unavailable",
  );
}

interface Body {
  contents: { parts: Record<string, unknown>[] }[];
  systemInstruction?: { parts: Record<string, unknown>[] };
  tools?: unknown[];
  generationConfig?: { responseMimeType?: string; responseSchema?: unknown; responseJsonSchema?: unknown };
}

function textOf(parts: Record<string, unknown>[]): string | null {
  let text = "";
  for (const part of parts) {
    if (typeof part.text !== "string" || Object.keys(part).length !== 1) return null;
    text += part.text;
  }
  return text;
}

export function promptOf({ contents, systemInstruction, tools, generationConfig = {} }: Body): DevicePrompt | null {
  if (tools?.length || contents.length !== 1) return null;
  const { responseMimeType: kind, responseSchema, responseJsonSchema: constraint } = generationConfig;
  const plain = kind === undefined || kind === "text/plain";
  if (responseSchema !== undefined || !(plain || (kind === "application/json" && constraint !== undefined))) return null;
  const system = systemInstruction ? textOf(systemInstruction.parts) : null;
  const text = textOf(contents[0]!.parts);
  if (text === null || (systemInstruction && system === null)) return null;
  return { system, text, constraint };
}

export async function deviceRoute(mode: InferenceMode | undefined, body: () => object): Promise<DevicePrompt | null> {
  if (mode !== InferenceMode.PREFER_ON_DEVICE && mode !== InferenceMode.ONLY_ON_DEVICE) return null;
  const prompt = promptOf(body() as Body);
  if (mode === InferenceMode.PREFER_ON_DEVICE) {
    return prompt && (await availability()) === "available" ? prompt : null;
  }
  if (!prompt) throw unsupported("the on-device model takes one text prompt, without tools or files");
  if ((await availability()) === "unavailable") throw unsupported("there is no on-device model here");
  return prompt;
}

export async function deviceAnswer(
  prompt: DevicePrompt,
  limit: number,
  cancel: AbortSignal | undefined,
): Promise<GenerateContentResponse> {
  const model = languageModel();
  if (!model) throw unsupported("there is no on-device model here");
  const text = await withDeadline("the on-device model", limit, cancel, async (signal) => {
    const system = prompt.system === null ? {} : { initialPrompts: [{ role: "system", content: prompt.system }] };
    const session = await model.create({ ...system, signal });
    try {
      return await session.prompt(prompt.text, { responseConstraint: prompt.constraint, signal });
    } finally {
      session.destroy();
    }
  }).catch((thrown) => {
    if (thrown instanceof FirebaseError) throw thrown;
    throw new AIError(AIErrorCode.RESPONSE_ERROR, "the on-device model failed");
  });
  return { candidates: [{ index: 0, content: { role: "model", parts: [{ type: "text", text }] }, finishReason: "STOP" }] };
}
