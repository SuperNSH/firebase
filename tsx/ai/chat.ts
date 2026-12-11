import { log } from "../core";
import { type Content, formatNewContent, type MessageInput, validateChatHistory } from "./content";
import type { RequestOptions, SingleRequestOptions, StartChatParams, StartTemplateChatParams } from "./requests";
import {
  blockMessage,
  type GenerateContentResponse,
  type GenerateContentResult,
  type GenerateContentStreamResult,
} from "./response";

interface Answered<T> {
  result: T;
  added: Content[];
}

export interface ChatTurns {
  generate(contents: Content[], options: SingleRequestOptions): Promise<Answered<GenerateContentResult>>;
  stream(contents: Content[], options: SingleRequestOptions): Promise<Answered<GenerateContentStreamResult>>;
}

export class ChatSessionBase<P extends { history?: Content[] }> {
  private readonly history: Content[];
  private last: Promise<unknown> = Promise.resolve();

  constructor(
    readonly params: P,
    readonly requestOptions: RequestOptions,
    private readonly turns: ChatTurns,
  ) {
    const history = params.history ?? [];
    validateChatHistory(history);
    this.history = [...history];
  }

  async getHistory(): Promise<Content[]> {
    await this.last;
    return [...this.history];
  }

  sendMessage(request: MessageInput, options?: SingleRequestOptions): Promise<GenerateContentResult> {
    return this.inOrder(async () => {
      const message = formatNewContent(request);
      const { result, added } = await this.turns.generate([...this.history, message], this.merged(options));
      this.record(message, added, result.response);
      return result;
    });
  }

  sendMessageStream(request: MessageInput, options?: SingleRequestOptions): Promise<GenerateContentStreamResult> {
    return new Promise((resolve, reject) => {
      void this.inOrder(async () => {
        const message = formatNewContent(request);
        const { result, added } = await this.turns.stream([...this.history, message], this.merged(options));
        resolve(result);
        this.record(message, added, await result.response);
      }).catch(reject);
    });
  }

  private merged(options: SingleRequestOptions | undefined): SingleRequestOptions {
    return { ...this.requestOptions, ...options };
  }

  private inOrder<T>(work: () => Promise<T>): Promise<T> {
    const result = this.last.then(work);
    this.last = result.catch(() => {});
    return result;
  }

  private record(message: Content, added: Content[], response: GenerateContentResponse): void {
    const candidate = response.candidates?.[0];
    if (!candidate) {
      const blocked = blockMessage(response);
      if (blocked) log("warn", "firebase-ai", `the message is not in the chat's history: ${blocked}`);
      return;
    }
    const { content } = candidate;
    this.history.push(message, ...added, { role: content?.role ?? "model", parts: content?.parts ?? [] });
  }
}

export class ChatSession extends ChatSessionBase<StartChatParams> {
  constructor(
    readonly model: string,
    params: StartChatParams,
    requestOptions: RequestOptions,
    turns: ChatTurns,
  ) {
    super(params, requestOptions, turns);
  }
}

export class TemplateChatSession extends ChatSessionBase<StartTemplateChatParams> {}
