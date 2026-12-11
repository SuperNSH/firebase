import { BackendType } from "./enums";
import type { ApiSettings } from "./request";
import {
  aggregateResponses,
  enhanceResponse,
  type EnhancedGenerateContentResponse,
  type GenerateContentResponse,
  type GenerateContentStreamResult,
  mapGoogleAIResponse,
} from "./response";

export function readResponse(api: ApiSettings, message: object): GenerateContentResponse {
  return api.backend.backendType === BackendType.GOOGLE_AI
    ? mapGoogleAIResponse(message)
    : (message as GenerateContentResponse);
}

function isWorthYielding({ candidates }: GenerateContentResponse): boolean {
  const first = candidates?.[0];
  return Boolean(
    first && (first.content?.parts || first.finishReason || first.citationMetadata || first.urlContextMetadata),
  );
}

class Replay<T> {
  private readonly items: T[] = [];
  private failure: { error: unknown } | null = null;
  private done = false;
  private wake: () => void = () => {};

  push(item: T): void {
    this.items.push(item);
    this.wake();
  }

  end(failure: { error: unknown } | null = null): void {
    this.failure = failure;
    this.done = true;
    this.wake();
  }

  async *read(): AsyncGenerator<T> {
    for (;;) {
      const next = this.items.shift();
      if (next !== undefined) yield next;
      else if (this.failure) throw this.failure.error;
      else if (this.done) return;
      else {
        await new Promise<void>((resolve) => {
          this.wake = resolve;
        });
      }
    }
  }
}

export function streamResult(api: ApiSettings, messages: AsyncGenerator<object>): GenerateContentStreamResult {
  const replay = new Replay<EnhancedGenerateContentResponse>();
  const collect = async () => {
    const responses: GenerateContentResponse[] = [];
    try {
      for await (const message of messages) {
        const response = readResponse(api, message);
        responses.push(response);
        if (isWorthYielding(response)) replay.push(enhanceResponse(response));
      }
      const whole = enhanceResponse(aggregateResponses(responses));
      replay.end();
      return whole;
    } catch (error) {
      replay.end({ error });
      throw error;
    }
  };
  const response = collect();
  response.catch(() => {});
  return { stream: replay.read(), response };
}
