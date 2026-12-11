import history from "../../../../contract/engine-vectors/ai/history.json";
import live from "../../../../contract/engine-vectors/ai/live.json";
import refusals from "../../../../contract/engine-vectors/ai/refusals.json";
import requests from "../../../../contract/engine-vectors/ai/requests.json";
import responses from "../../../../contract/engine-vectors/ai/responses.json";
import schemas from "../../../../contract/engine-vectors/ai/schemas.json";
import sse from "../../../../contract/engine-vectors/ai/sse.json";

export type Backend = "googleAI" | "agentPlatform";

export interface RequestVector {
  name: string;
  backend: Backend;
  location?: string;
  call: "generateContent" | "countTokens" | "chat" | "template" | "templateChat";
  params?: object;
  chat?: object;
  request: unknown;
  url: string;
  body: object;
}

export interface ResponseVector {
  name: string;
  backend: Backend;
  status: number;
  response: unknown;
  expect: {
    code?: string;
    kind?: string;
    status?: number;
    text?: string;
    thoughtSummary?: string | null;
    functionCalls?: string[];
    inlineData?: number;
  };
}

export interface SseVector {
  name: string;
  backend: Backend;
  chunks: string[];
  texts: string[];
  code?: string;
  whole?: { code?: string; text?: string; totalTokenCount?: number | null; signatures?: string[] };
}

export const historyVectors = history as { name: string; history: object[]; code: string | null }[];
export const refusalVectors = refusals as { name: string; params: object; code: string }[];
export const requestVectors = requests as unknown as RequestVector[];
export const responseVectors = responses as unknown as ResponseVector[];
export const schemaVectors = schemas as { openApi: object; json: object };
export const sseVectors = sse as unknown as SseVector[];
export const liveVectors = live as unknown as {
  setups: { name: string; backend: Backend; params: object; resumption?: object; url: string; setup: object }[];
  messages: { server: object; message: object | null }[];
  sent: object[];
};
