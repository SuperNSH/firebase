import { describe, expect, test } from "nsh/test";
import errors from "../../../../contract/engine-vectors/functions/errors.json";
import serializer from "../../../../contract/engine-vectors/functions/serializer.json";
import streams from "../../../../contract/engine-vectors/functions/stream.json";
import { demoOptions, FirebaseError, initializeApp } from "nsh-firebase/core";
import { Functions, httpsCallable, httpsCallableFromUrl, type HttpsCallableStreamResult } from "nsh-firebase/functions";

const functions = new Functions(initializeApp(demoOptions(), "functions-contract"));

interface Sent {
  body: string;
  headers: Record<string, string>;
}

async function answering<T>(answer: (body: unknown, headers: Record<string, string>) => Response, run: () => Promise<T>): Promise<T> {
  const real = globalThis.fetch;
  globalThis.fetch = (async (_url: unknown, init: Sent) => answer(JSON.parse(init.body), init.headers)) as unknown as typeof fetch;
  try {
    return await run();
  } finally {
    globalThis.fetch = real;
  }
}

const replying = (status: number, body: unknown) => () =>
  new Response(typeof body === "string" ? body : JSON.stringify(body), { status });

const call = (status: number, body: unknown) => answering(replying(status, body), () => functions.call("f"));

async function sent(data: unknown): Promise<unknown> {
  let seen: unknown;
  await answering(
    (body) => {
      seen = body;
      return new Response('{"result":null}');
    },
    () => functions.call("f", data),
  );
  return (seen as { data: unknown }).data;
}

function shown(error: unknown) {
  const { code, message, details } = error as FirebaseError;
  return { code, message: message.slice(code.length + 2), details: details ?? null };
}

describe("the functions wire format", () => {
  for (const { integer, wire } of serializer.encode) {
    test(`sends ${integer} wrapped`, async () => {
      expect(await sent({ n: [BigInt(integer)] })).toEqual({ n: [wire] });
    });
  }

  for (const { integer, wire } of serializer.decode) {
    test(`reads ${JSON.stringify(wire.value)} as ${integer}`, async () => {
      const result = (await call(200, { result: { n: [wire] } })) as { n: unknown[] };
      expect(String(result.n[0])).toBe(integer);
    });
  }

  for (const wire of serializer.decodeFails) {
    test(`cannot read ${JSON.stringify(wire)}`, async () => {
      const error = await call(200, { result: [wire] }).catch(shown);
      expect(error).toMatchObject({ code: "functions/failed-to-parse-wrapped-number" });
    });
  }

  for (const value of serializer.unchanged) {
    test(`keeps ${JSON.stringify(value)}`, async () => {
      expect(await sent(value)).toEqual(value);
      expect(await call(200, { result: value })).toEqual(value);
    });
  }

  test("what JSON cannot hold is an unsupported type", async () => {
    for (const value of [Number.NaN, Symbol("s"), () => 1, 2n ** 64n, new Date(Number.NaN)]) {
      expect(await functions.call("f", { value }).catch(shown)).toMatchObject({ code: "functions/unsupported-type" });
    }
  });

  test("dates, typed arrays and missing values have a wire form", async () => {
    const data = { at: new Date(0), bytes: new Uint8Array([1, 2]), none: undefined };
    expect(await sent(data)).toEqual({ at: "1970-01-01T00:00:00.000Z", bytes: [1, 2], none: null });
  });

  for (const { status, body, code, message, details } of errors) {
    test(`${code} from ${JSON.stringify(body)}`, async () => {
      expect(await call(status, body).catch(shown)).toEqual({ code, message, details });
    });
  }
});

test("tokens go with a call, but not in the clear to another machine", async () => {
  const app = initializeApp(demoOptions(), "functions-tokens");
  app.setAuthTokenProvider(async () => "id-token");
  app.setAppCheckTokenProvider(async ({ limitedUse }) => (limitedUse ? "once-token" : "check-token"));
  const careful = new Functions(app).withMessagingToken(async () => "push-token");
  const careless = new Functions(app).withAuth(() => "own-token");
  careless.allowInsecureTokenAttachment = true;
  const seen: unknown[] = [];
  await answering(
    (_, headers) => {
      seen.push(["Authorization", "X-Firebase-AppCheck", "Firebase-Instance-ID-Token"].map((name) => headers[name] ?? null));
      return new Response('{"result":null}');
    },
    async () => {
      await httpsCallable(careful, "f")();
      await httpsCallable(careful, "f", { limitedUseAppCheckTokens: true })();
      await httpsCallableFromUrl(careful, "https://fn.test/f")();
      await httpsCallableFromUrl(careful, "http://lan.test/f")();
      await httpsCallableFromUrl(careful, "http://localhost.lan.test/f")();
      await httpsCallableFromUrl(careless, "http://lan.test/f")();
    },
  );
  expect(seen).toEqual([
    ["Bearer id-token", "check-token", "push-token"],
    ["Bearer id-token", "once-token", "push-token"],
    ["Bearer id-token", "check-token", "push-token"],
    [null, null, null],
    [null, null, null],
    ["Bearer own-token", "check-token", null],
  ]);
});

test("httpsCallable answers an object with the data", async () => {
  const callable = httpsCallable<{ a: number }, { sum: number }>(functions, "f");
  expect(await answering(replying(200, { result: { sum: 3 } }), () => callable({ a: 1 }))).toEqual({ data: { sum: 3 } });
});

function streamed(status: number, chunks: string[]): Response {
  const bytes = new TextEncoder();
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(bytes.encode(chunk));
      controller.close();
    },
  });
  return new Response(body, { status });
}

async function drained({ data, stream }: HttpsCallableStreamResult) {
  const messages: unknown[] = [];
  let thrown: unknown = null;
  try {
    for await (const message of stream) messages.push(message);
  } catch (error) {
    thrown = shown(error);
  }
  const outcome = await data.then(
    (result) => ({ result }),
    (error) => ({ error: shown(error) }),
  );
  return { messages, thrown, outcome };
}

describe("a functions stream", () => {
  for (const { name, status, chunks, messages, ...end } of streams as {
    name: string;
    status: number;
    chunks: string[];
    messages: unknown[];
    result?: unknown;
    error?: { code: string; message: string; details: unknown };
  }[]) {
    test(name, async () => {
      const outcome = await answering(
        () => streamed(status, chunks),
        () => drained(functions.stream("f")),
      );
      expect(outcome).toEqual({ messages, thrown: end.error ?? null, outcome: end });
    });
  }
});
