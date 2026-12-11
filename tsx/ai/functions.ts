import type { Content, FunctionCall, FunctionResponse } from "./content";
import type { FunctionReference, SingleRequestOptions, TemplateTool, Tool } from "./requests";
import type { EnhancedGenerateContentResponse } from "./response";

const DEFAULT_MAX_CALLS = 10;

type References = Map<string, FunctionReference>;

function referencesOf(tools: (Tool | TemplateTool)[] | undefined): References {
  const declarations = (tools ?? []).flatMap((tool) => ("functionDeclarations" in tool && tool.functionDeclarations) || []);
  return new Map(
    declarations.flatMap(({ name, functionReference }) =>
      functionReference ? [[name, functionReference] as const] : [],
    ),
  );
}

function responseObject(value: unknown): object {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? value : { result: value };
}

async function answer(calls: FunctionCall[], references: References): Promise<FunctionResponse[] | null> {
  const responses: FunctionResponse[] = [];
  for (const { id, name, args } of calls) {
    const reference = references.get(name);
    if (!reference) return null;
    responses.push({ ...(id === undefined ? {} : { id }), name, response: responseObject(await reference(args ?? {})) });
  }
  return responses;
}

export interface FunctionRounds<T> {
  tools: (Tool | TemplateTool)[] | undefined;
  options: SingleRequestOptions;
  responseOf(result: T): EnhancedGenerateContentResponse | Promise<EnhancedGenerateContentResponse>;
  again(added: Content[]): Promise<T>;
}

export async function answerFunctionCalls<T>(
  first: T,
  { tools, options, responseOf, again }: FunctionRounds<T>,
): Promise<{ result: T; added: Content[] }> {
  const references = referencesOf(tools);
  const added: Content[] = [];
  let result = first;
  if (references.size === 0) return { result, added };
  for (let left = options.maxSequentialFunctionCalls ?? DEFAULT_MAX_CALLS; left > 0; left -= 1) {
    const response = await responseOf(result);
    const calls = response.functionCalls();
    const responses = calls && (await answer(calls, references));
    if (!responses) break;
    const asked = response.candidates![0].content;
    added.push(
      { ...asked, role: asked.role ?? "model" },
      {
        role: "function",
        parts: responses.map((functionResponse) => ({ type: "functionResponse", functionResponse })),
      },
    );
    result = await again(added);
  }
  return { result, added };
}
