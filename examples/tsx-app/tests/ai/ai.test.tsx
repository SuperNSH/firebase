import { describe, expect, open, test } from "nsh/test";
import {
  historyVectors,
  liveVectors,
  refusalVectors,
  requestVectors,
  responseVectors,
  schemaVectors,
  sseVectors,
} from "./vectors";

const ANYWHERE = "POST https://firebasevertexai.googleapis.com/*";

interface Reply {
  status?: number;
  headers?: Record<string, string>;
  body?: unknown;
  error?: string;
  delay?: number;
  parts?: { body: string; delay?: number }[];
  open?: boolean;
}

interface Sent {
  url: string;
  headers: Record<string, string>;
  body: any;
}

async function run(scenario: string, replies: Reply[] = []): Promise<{ result: any; sent: Sent[] }> {
  const left = [...replies];
  const app = await open("./App.tsx", {
    clock: {},
    network: { [ANYWHERE]: () => left.shift() ?? { error: "no reply is left" } },
    host: { params: { scenario } },
  });
  await app.waitUntil(() => !app.texts().includes("running"), { timeout: 60_000 });
  const sent = app.requests().map(({ url, headers, body }) => ({
    url,
    headers: headers as Record<string, string>,
    body: JSON.parse(body ?? "null"),
  }));
  return { result: JSON.parse(app.texts().join("")), sent };
}

const candidate = (...parts: object[]) => ({ candidates: [{ content: { role: "model", parts } }] });
const said = (text: string): Reply => ({ body: candidate({ text }) });
const calling = (...calls: object[]): Reply => ({ body: candidate(...calls.map((functionCall) => ({ functionCall }))) });
const event = (message: object) => `data: ${JSON.stringify(message)}\r\n\r\n`;
const streaming = (...messages: object[]): Reply => chunks(messages.map(event));
const chunks = ([body = "", ...rest]: string[]): Reply => ({
  body,
  headers: { "content-type": "text/event-stream" },
  parts: rest.map((part) => ({ body: part, delay: 20 })),
});
const texts = ({ body }: Sent): string[] =>
  (body.contents ?? body.history).map((content: any) => content.parts.map((part: any) => part.text ?? Object.keys(part)[0]).join());
const header = ({ headers }: Sent, name: string): string | undefined =>
  Object.entries(headers).find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1];

const CITY = { id: "1", name: "weather", args: { city: "Oslo" } };

describe("generate", () => {
  test("the on-device mode asks the browser's model and says when there is none", async () => {
    const { result, sent } = await run("on-device", [said("from the cloud")]);
    expect(result).toEqual([
      ["ai/unsupported", "from the cloud"],
      "be brief|hi",
      ["|hi"],
      "ai/unsupported",
      "ai/unsupported",
    ]);
    expect(sent.length).toBe(1);
  });

  test("every request vector goes out as both languages write it", async () => {
    const { result, sent } = await run("requests", requestVectors.map(() => ({ body: { ...candidate({ text: "ok" }), totalTokens: 1 } })));
    expect(result).toEqual([]);
    expect(sent.map(({ url, body }) => ({ url, body }))).toEqual(requestVectors.map(({ url, body }) => ({ url, body })));
  });

  test("a request the backend cannot take is refused before it goes out", async () => {
    const { result, sent } = await run("refusals");
    expect(result).toEqual(refusalVectors.map(({ code }) => code));
    expect(sent).toEqual([]);
  });

  test("every response vector reads the same", async () => {
    const { result } = await run("responses", responseVectors.map(({ status, response }) => ({ status, body: response })));
    expect(result).toEqual(responseVectors.map((vector) => vector.expect));
  });

  test("the requests carry the app's identity and its tokens", async () => {
    const { result, sent } = await run("headers", [said("a"), said("b")]);
    const [first, second] = sent;
    expect(header(first, "x-goog-api-key")).toBe("demo-nsh-fake-api-key");
    expect(header(first, "content-type")).toBe("application/json");
    expect(header(first, "authorization")).toBe("Firebase user-token");
    expect(header(first, "x-firebase-appcheck")).toBe("check-token");
    expect(header(first, "x-firebase-appid")).toBe("1:000000000000:web:demo-nsh");
    expect(header(second, "x-firebase-appid")).toBe(undefined);
    expect(result[0]).toBe(true);
    expect(result[1]).not.toBe(true);
  });

  test("a request ends by its timeout or its signal", async () => {
    const half = event(candidate({ text: "a" }));
    const { result } = await run("deadlines", [{ body: half, open: true }, { ...said("late"), delay: 5_000 }]);
    expect(result).toEqual(["core/cancelled", "core/cancelled", "core/timeout", "core/timeout"]);
  });

  test("a network failure and a host the app may not reach keep their codes", async () => {
    const { result } = await run("network", [{ error: "offline" }, { error: "offline" }]);
    expect(result).toEqual(["core/network", "core/network", "core/access-denied", "core/access-denied"]);
  });

  test("what cannot make a request is refused", async () => {
    const { result } = await run("arguments");
    expect(result).toEqual([
      "ai/no-model",
      "ai/no-api-key",
      "ai/no-project-id",
      "ai/no-app-id",
      "ai/invalid-content",
      "ai/invalid-content",
    ]);
  });

  test("the schema builders write their vectors", async () => {
    const { result } = await run("schemas");
    expect(result.openApi).toEqual(schemaVectors.openApi);
    expect(result.json).toEqual(schemaVectors.json);
    expect(result.refused).toEqual(Array(4).fill("ai/invalid-schema"));
  });
});

describe("stream", () => {
  test("every event stream reads the same", async () => {
    const { result, sent } = await run("sse", sseVectors.map((vector) => chunks(vector.chunks)));
    expect(sent.every(({ url }) => url.endsWith(":streamGenerateContent?alt=sse"))).toBe(true);
    const expected = sseVectors.map(({ texts, code, whole }) =>
      code ? { texts, code, whole: code } : { texts, whole: whole!.code ? whole : { signatures: [], ...whole } },
    );
    expect(result).toEqual(expected);
  });

  test("a chunk is read while the response goes on", async () => {
    const { result } = await run("streaming", [streaming(candidate({ text: "a" }), candidate({ text: "b" }))]);
    expect(result).toEqual(["a", "open", "ab"]);
  });

  test("a failed stream nobody reads leaves no unhandled rejection", async () => {
    const { result } = await run("unread", [chunks(["data: {oops\n\n"])]);
    expect(result).toBe("ai/parse-failed");
  });
});

describe("chat", () => {
  test("every history is judged the same", async () => {
    const { result } = await run("history");
    expect(result).toEqual(historyVectors.map(({ code }) => code));
  });

  test("messages go in order with the history, and a failure leaves no trace", async () => {
    const { result, sent } = await run("chat", [said("1"), { status: 500 }, said("3"), said("4")]);
    expect(result).toEqual({
      texts: ["1", "3", "4"],
      failed: "ai/fetch-error",
      history: ["user:a", "model:1", "user:c", "model:3", "user:d", "model:4"],
      given: [],
    });
    expect(sent.map(texts)).toEqual([
      ["a"],
      ["a", "1", "b"],
      ["a", "1", "c"],
      ["a", "1", "c", "3", "d"],
    ]);
  });

  test("a streamed message joins the history when it ends", async () => {
    const { result, sent } = await run("chatStream", [
      streaming(candidate({ text: "1" }), candidate({ text: "2" })),
      chunks([event(candidate({ text: "x" })), "data: {oops\n\n"]),
      streaming({ promptFeedback: { blockReason: "SAFETY" } }),
      streaming(candidate({ text: "4" })),
      said("5"),
    ]);
    expect(result).toEqual({
      texts: ["1", "2"],
      codes: ["ai/parse-failed", null],
      last: "4",
      after: "5",
      history: ["user:a", "model:1,2", "user:d", "model:4", "user:e", "model:5"],
    });
    expect(texts(sent[4])).toEqual(["a", "1,2", "d", "4", "e"]);
  });
});

describe("function calling", () => {
  test("the functions answer, and the model goes on", async () => {
    const { result, sent } = await run("functions", [calling(CITY, { name: "answer", args: {} }), said("warm")]);
    expect(result).toBe("warm");
    expect(sent[1].body.contents).toEqual([
      { role: "user", parts: [{ text: "hi" }] },
      { role: "model", parts: [{ functionCall: CITY }, { functionCall: { name: "answer", args: {} } }] },
      {
        role: "function",
        parts: [
          { functionResponse: { id: "1", name: "weather", response: { city: "Oslo", warm: true } } },
          { functionResponse: { name: "answer", response: { result: 42 } } },
        ],
      },
    ]);
    expect(sent[0].body.tools).toEqual([
      { functionDeclarations: [{ name: "weather", description: "the weather" }, { name: "answer", description: "the answer" }] },
    ]);
  });

  test("a chat answers calls in both modes and keeps them in its history", async () => {
    const { result, sent } = await run("functionsInChat", [
      calling(CITY),
      said("warm"),
      streaming(candidate({ functionCall: CITY })),
      streaming(candidate({ text: "still warm" })),
    ]);
    const turn = ["model:functionCall", "function:functionResponse"];
    expect(result).toEqual({
      text: "warm",
      texts: ["still warm"],
      history: ["user:hi", ...turn, "model:warm", "user:again", ...turn, "model:still warm"],
    });
    expect(texts(sent[3])).toEqual(["hi", "functionCall", "functionResponse", "warm", "again", "functionCall", "functionResponse"]);
  });

  test("a template chat answers calls", async () => {
    const { result, sent } = await run("functionsInTemplateChat", [calling(CITY), said("warm")]);
    expect(result).toEqual({
      text: "warm",
      history: ["user:hi", "model:functionCall", "function:functionResponse", "model:warm"],
    });
    expect(texts(sent[1])).toEqual(["hi", "functionCall", "functionResponse"]);
  });

  test("a call without its function is left to the app", async () => {
    const { result, sent } = await run("functionsLeft", [calling(CITY, { name: "manual", args: {} })]);
    expect(result).toEqual(["weather", "manual"]);
    expect(sent.length).toBe(1);
  });

  test("the rounds of calls end at their limit", async () => {
    const { result, sent } = await run("functionsEndless", [calling(CITY), calling(CITY), calling(CITY)]);
    expect(result).toBe(1);
    expect(sent.length).toBe(3);
  });

  test("a stream outside a chat hands its calls to the app", async () => {
    const { result, sent } = await run("functionsStreamed", [streaming(candidate({ functionCall: CITY }))]);
    expect(result).toBe(1);
    expect(sent.length).toBe(1);
  });

  test("a function that fails fails the call", async () => {
    const call = { name: "broken", args: {} };
    const { result } = await run("functionsBroken", [calling(call), streaming(candidate({ functionCall: call }))]);
    expect(result).toEqual(["Error: broken function", "Error: broken function", 0]);
  });
});

describe("live", () => {
  test("every session opens with its setup", async () => {
    const { result } = await run("liveSetups");
    expect(result).toEqual(liveVectors.setups.map(({ url, setup }) => ({ url, client: true, written: [{ setup }] })));
  });

  test("the server's messages arrive in order until it hangs up", async () => {
    const { result } = await run("liveMessages");
    const known = liveVectors.messages.flatMap(({ message }) => message ?? []);
    expect(result).toEqual({ messages: [...known, known[0]], code: null, isClosed: true });
  });

  test("what the app sends goes out as it should", async () => {
    const { result } = await run("liveSends");
    expect(result).toEqual(liveVectors.sent);
  });

  test("a session that ends says why", async () => {
    const { result } = await run("liveEnds");
    expect(result).toEqual([
      "ai/session-closed",
      "ai/fetch-error",
      "ai/parse-failed",
      "ai/fetch-error",
      null,
      "ai/request-error",
      "ai/session-closed",
    ]);
  });

  test("closing a session, or deleting its app, ends it", async () => {
    const { result } = await run("liveCloses");
    expect(result).toEqual([{ messages: [], code: null }, 1000, true, 1000]);
  });

  test("a session resumes on a new socket", async () => {
    const { result } = await run("liveResumes");
    expect(result).toEqual({
      refused: "ai/unsupported",
      before: { messages: [], code: null },
      after: { messages: [{ type: "serverContent", turnComplete: true }], code: null },
      setups: [null, {}, { handle: "h" }],
    });
  });

  test("a setup the server does not complete fails", async () => {
    const { result } = await run("liveRefusals");
    expect(result).toEqual([
      ["ai/response-error", 1000],
      ["ai/fetch-error", 1000],
      ["ai/session-closed", 1008],
      ["core/timeout", 1000],
    ]);
  });

  test("a socket that cannot open fails", async () => {
    const { result } = await run("liveUnreachable");
    expect(result).toBe("core/network");
  });
});

test("the Vertex AI names reach the Agent Platform", async () => {
  const { result, sent } = await run("vertexai", [said("a"), said("b")]);
  expect(result).toEqual({ type: "vertexAI", location: "us-central1", error: true, codes: true, live: "ai/no-model" });
  expect(sent.map(({ url }) => url.split("/locations/")[1])).toEqual([
    "us-central1/publishers/google/models/gemini-x:generateContent",
    "asia-east1/publishers/google/models/gemini-x:generateContent",
  ]);
});
