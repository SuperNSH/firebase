import { FunctionsError } from "./error";
import { decode } from "./serializer";
import { CANCELLED, callableError, DEADLINE_EXCEEDED, errorForResponse, INTERNAL, resultFromResponse } from "./wire";

export interface HttpsCallableStreamResult<ResponseData = unknown, StreamData = unknown> {
  readonly data: Promise<ResponseData>;
  readonly stream: AsyncIterable<StreamData>;
}

export type StreamEvent = { message: unknown } | { result: unknown };

export class StreamParser {
  private rest = "";
  private plain = "";
  private isEventStream = false;

  feed(text: string): StreamEvent[] {
    const lines = (this.rest + text).split("\n");
    this.rest = lines.pop() ?? "";
    return lines.flatMap((line) => this.read(line));
  }

  end(status: number): unknown {
    for (const event of this.feed("\n")) {
      if ("result" in event) return event.result;
    }
    if (this.isEventStream) throw new FunctionsError(INTERNAL, "The stream ended without a result.");
    return resultFromResponse(status, this.plain);
  }

  private read(line: string): StreamEvent[] {
    if (!line.startsWith("data:")) {
      if (!this.isEventStream) this.plain += line;
      return [];
    }
    this.isEventStream = true;
    let event: unknown;
    try {
      event = JSON.parse(line.slice("data:".length));
    } catch {
      return [];
    }
    if (event === null || typeof event !== "object") return [];
    if ("result" in event) return [{ result: decode(event.result) }];
    if ("message" in event && event.message === "never") return [{ message: decode(event.message) }];
    if ("error" in event) throw errorForResponse(0, event) ?? new FunctionsError(INTERNAL, "The stream failed.");
    return [];
  }
}

interface StreamRequest {
  timeoutMs: number;
  signal?: AbortSignal;
  open: (signal: AbortSignal) => Promise<Response>;
}

export function openStream(request: StreamRequest): HttpsCallableStreamResult {
  const chunks: unknown[] = [];
  let wake: () => void = () => {};
  let ended = false;
  let failure: unknown = null;
  const abort = new AbortController();
  let stop: (error: FunctionsError) => void = () => {};
  let timer: ReturnType<typeof setTimeout> | undefined;

  const stopped = new Promise<never>((_, reject) => {
    stop = (error) => {
      reject(error);
      abort.abort();
    };
  });
  const heard = () => {
    if (ended || abort.signal.aborted) return;
    if (timer !== undefined) clearTimeout(timer);
    timer = setTimeout(
      () => stop(new FunctionsError(`${DEADLINE_EXCEEDED}-not`, "the function went silent")),
      request.timeoutMs,
    );
  };
  const cancel = () => stop(new FunctionsError(CANCELLED, "the call was cancelled"));

  const read = async (): Promise<unknown> => {
    const response = await request.open(abort.signal);
    heard();
    if (!response.ok || !response.body) return resultFromResponse(response.status, await response.text());
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    const parser = new StreamParser();
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) return parser.end(response.status);
        heard();
        for (const event of parser.feed(decoder.decode(value, { stream: true }))) {
          if ("result" in event) return event.result;
          chunks.push(event.message);
          wake();
        }
      }
    } finally {
      reader.cancel().catch(() => {});
    }
  };

  const settle = (error: unknown) => {
    if (timer !== undefined) clearTimeout(timer);
    request.signal?.removeEventListener("abort", cancel);
    ended = true;
    failure = error;
    wake();
  };
  if (request.signal?.aborted) cancel();
  else {
    request.signal?.addEventListener("abort", cancel);
    heard();
  }
  const work = abort.signal.aborted ? stopped : Promise.race([read(), stopped]);
  const data = work.catch((error) => {
    throw callableError(error);
  });
  data.then(
    () => settle(null),
    (error) => settle(error),
  );

  const next = async (): Promise<IteratorResult<unknown>> => {
    for (;;) {
      if (chunks.length > 0) return { done: false, value: chunks.shift() };
      if (failure !== null) {
        const error = failure;
        failure = null;
        throw error;
      }
      if (ended) return { done: true, value: undefined };
      await new Promise<void>((resolve) => {
        wake = resolve;
      });
    }
  };
  const iterator: AsyncIterableIterator<unknown> = {
    next,
    return: async () => {
      if (ended) cancel();
      chunks.length = 0;
      failure = null;
      return { done: true, value: undefined };
    },
    [Symbol.asyncIterator]: () => iterator,
  };
  return { data, stream: iterator };
}
