import { platform } from "nsh";
import { connectSocket, log, toFirebaseError, withDeadline } from "../core";
import { type AI, AIModel } from "./ai";
import {
  type Content,
  formatNewContent,
  formatSystemInstruction,
  type FunctionCall,
  type FunctionResponse,
  type GenerativeContentBlob,
  type MessageInput,
  wireContent,
  wireFunctionResponse,
} from "./content";
import { LiveResponseType } from "./enums";
import { AIError, AIErrorCode } from "./error";
import { type ApiSettings, identityHeaders, parseMessage } from "./request";
import type {
  ActivityDetectionConfig,
  LiveGenerationConfig,
  LiveModelParams,
  RealtimeInputConfig,
  SessionResumptionConfig,
  Tool,
  ToolConfig,
} from "./requests";

const SETUP_TIMEOUT_MS = 30_000;
const NORMAL_CLOSES = [1000, 1001, 1005];

export interface LiveSocket {
  read(): Promise<string | Uint8Array | null>;
  write(message: string): Promise<unknown>;
  close(code?: number, reason?: string): Promise<unknown>;
  readonly closeCode: number | null;
  readonly closeReason: string | null;
}

export type LiveConnector = (url: string, headers?: Record<string, string>) => Promise<LiveSocket>;

export interface Transcription {
  text?: string;
  finished?: boolean;
}

export interface LiveServerContent {
  type: "serverContent";
  modelTurn?: Content;
  turnComplete?: boolean;
  interrupted?: boolean;
  inputTranscription?: Transcription;
  outputTranscription?: Transcription;
}

export interface LiveServerToolCall {
  type: "toolCall";
  functionCalls: FunctionCall[];
}

export interface LiveServerToolCallCancellation {
  type: "toolCallCancellation";
  functionIds: string[];
}

export interface LiveServerGoingAwayNotice {
  type: "goingAwayNotice";
  timeLeft: number;
}

export interface LiveSessionResumptionUpdate {
  type: "sessionResumptionUpdate";
  newHandle?: string;
  resumable?: boolean;
  lastConsumedClientMessageIndex?: number;
}

export type LiveServerMessage =
  | LiveServerContent
  | LiveServerToolCall
  | LiveServerToolCallCancellation
  | LiveServerGoingAwayNotice
  | LiveSessionResumptionUpdate;

interface WireServerMessage {
  setupComplete?: object;
  serverContent?: Omit<LiveServerContent, "type">;
  toolCall?: { functionCalls?: FunctionCall[] };
  toolCallCancellation?: { ids?: string[] };
  goAway?: { timeLeft?: string };
  sessionResumptionUpdate?: Omit<LiveSessionResumptionUpdate, "type">;
}

function secondsOf(duration: string | undefined): number {
  const seconds = duration?.endsWith("s") ? Number(duration.slice(0, -1)) : 0;
  return Number.isNaN(seconds) ? 0 : seconds;
}

function liveMessage(message: WireServerMessage): LiveServerMessage | null {
  if (message.serverContent) return { type: LiveResponseType.SERVER_CONTENT, ...message.serverContent };
  if (message.toolCall) {
    return { type: LiveResponseType.TOOL_CALL, functionCalls: message.toolCall.functionCalls ?? [] };
  }
  if (message.toolCallCancellation) {
    return { type: LiveResponseType.TOOL_CALL_CANCELLATION, functionIds: message.toolCallCancellation.ids ?? [] };
  }
  if (message.goAway) {
    return { type: LiveResponseType.GOING_AWAY_NOTICE, timeLeft: secondsOf(message.goAway.timeLeft) };
  }
  if (message.sessionResumptionUpdate) {
    return { type: LiveResponseType.SESSION_RESUMPTION_UPDATE, ...message.sessionResumptionUpdate };
  }
  return null;
}

function textOf(data: string | Uint8Array): string {
  return typeof data === "string" ? data : new TextDecoder().decode(data);
}

function closedByServer({ closeCode, closeReason }: LiveSocket): AIError {
  const reason = closeReason ? `: ${closeReason}` : "";
  return new AIError(
    AIErrorCode.SESSION_CLOSED,
    `the server closed the Live session with the code ${closeCode}${reason}`,
  );
}

function closeQuietly(socket: LiveSocket, reason: string): Promise<void> {
  return socket.close(1000, reason).then(
    () => {},
    () => {},
  );
}

export class LiveSession {
  isClosed = true;
  private socket: LiveSocket | null = null;
  private lastRead: Promise<unknown> = Promise.resolve();
  private stopWatchingApp: () => void = () => {};

  private constructor(
    private readonly api: ApiSettings,
    private readonly setup: object,
    private readonly resumable: boolean,
    private readonly connector: LiveConnector,
  ) {}

  static async open(
    api: ApiSettings,
    setup: object,
    resumption: SessionResumptionConfig | undefined,
    connector: LiveConnector,
  ): Promise<LiveSession> {
    const session = new LiveSession(api, setup, resumption !== undefined, connector);
    await session.connect(resumption);
    return session;
  }

  async resumeSession(resumption?: SessionResumptionConfig): Promise<void> {
    if (!this.resumable) {
      throw new AIError(AIErrorCode.UNSUPPORTED, "the Live session was opened without a sessionResumption config");
    }
    await this.close();
    await this.connect(resumption);
  }

  async send(request: MessageInput, turnComplete = true): Promise<void> {
    await this.write({ clientContent: { turns: [wireContent(formatNewContent(request))], turnComplete } });
  }

  async sendTextRealtime(text: string): Promise<void> {
    await this.write({ realtimeInput: { text } });
  }

  async sendAudioRealtime(audio: GenerativeContentBlob): Promise<void> {
    await this.write({ realtimeInput: { audio } });
  }

  async sendVideoRealtime(video: GenerativeContentBlob): Promise<void> {
    await this.write({ realtimeInput: { video } });
  }

  async sendStartActivityRealtime(): Promise<void> {
    await this.write({ realtimeInput: { activityStart: {} } });
  }

  async sendStopActivityRealtime(): Promise<void> {
    await this.write({ realtimeInput: { activityEnd: {} } });
  }

  async sendFunctionResponses(functionResponses: FunctionResponse[]): Promise<void> {
    await this.write({ toolResponse: { functionResponses: functionResponses.map(wireFunctionResponse) } });
  }

  async *receive(): AsyncGenerator<LiveServerMessage> {
    const { socket } = this;
    if (this.isClosed || !socket) {
      throw new AIError(AIErrorCode.SESSION_CLOSED, "the Live session is closed");
    }
    for (;;) {
      const data = await this.read(socket);
      if (data === null) return;
      const message = liveMessage(parseMessage(textOf(data)));
      if (message) yield message;
      else log("warn", "firebase-ai", "the Live session got a message of an unknown kind");
    }
  }

  async close(): Promise<void> {
    if (this.isClosed) return;
    this.ended();
    if (this.socket) await closeQuietly(this.socket, "Client closed session.");
  }

  private ended(): void {
    this.isClosed = true;
    this.stopWatchingApp();
  }

  private async connect(resumption: SessionResumptionConfig | undefined): Promise<void> {
    const { app, backend } = this.api;
    const url = `${app.serviceUrl("ai").replace(/^http/, "ws")}${backend.socketPath()}?key=${encodeURIComponent(app.options.apiKey)}`;
    const headers = platform.os === "web" ? undefined : await identityHeaders(this.api);
    this.socket = await withDeadline("the Live session", SETUP_TIMEOUT_MS, undefined, async (signal) => {
      const socket = await this.connector(url, headers);
      const drop = () => void closeQuietly(socket, "Handshake failure");
      signal.addEventListener("abort", drop);
      try {
        if (signal.aborted) throw new AIError(AIErrorCode.SESSION_CLOSED, "the Live session opened too late");
        await this.shakeHands(socket, resumption);
        return socket;
      } catch (error) {
        drop();
        throw error;
      }
    }).catch((error) => {
      throw toFirebaseError(error);
    });
    this.isClosed = false;
    this.lastRead = Promise.resolve();
    this.stopWatchingApp = app.onDelete(() => this.close());
  }

  private async shakeHands(socket: LiveSocket, resumption: SessionResumptionConfig | undefined): Promise<void> {
    await socket.write(JSON.stringify({ setup: { ...this.setup, sessionResumption: resumption } }));
    const data = await socket.read();
    if (data === null) throw closedByServer(socket);
    const message: WireServerMessage = parseMessage(textOf(data));
    if (!message.setupComplete) {
      throw new AIError(AIErrorCode.RESPONSE_ERROR, "the server did not complete the setup of the Live session");
    }
  }

  private async write(message: object): Promise<void> {
    if (this.isClosed || !this.socket) {
      throw new AIError(AIErrorCode.REQUEST_ERROR, "the Live session is closed");
    }
    try {
      await this.socket.write(JSON.stringify(message));
    } catch (error) {
      throw new AIError(AIErrorCode.REQUEST_ERROR, `the Live session could not send: ${toFirebaseError(error).code}`);
    }
  }

  private read(socket: LiveSocket): Promise<string | Uint8Array | null> {
    const data = this.lastRead.then(async () => {
      if (this.isClosed || socket !== this.socket) return null;
      return this.readOpen(socket);
    });
    this.lastRead = data.catch(() => {});
    return data;
  }

  private async readOpen(socket: LiveSocket): Promise<string | Uint8Array | null> {
    let data: string | Uint8Array | null;
    try {
      data = await socket.read();
    } catch (error) {
      if (this.isClosed || socket !== this.socket) return null;
      this.ended();
      throw new AIError(AIErrorCode.FETCH_ERROR, `the Live session failed: ${toFirebaseError(error).code}`);
    }
    if (data !== null || this.isClosed || socket !== this.socket) return data;
    this.ended();
    if (socket.closeCode !== null && !NORMAL_CLOSES.includes(socket.closeCode)) throw closedByServer(socket);
    return null;
  }
}

function wireDetection({ startSensitivity, endSensitivity, ...rest }: ActivityDetectionConfig): object {
  return {
    ...rest,
    startOfSpeechSensitivity: startSensitivity && `START_${startSensitivity}`,
    endOfSpeechSensitivity: endSensitivity && `END_${endSensitivity}`,
  };
}

function wireRealtimeInput({ automaticActivityDetection: detection, ...rest }: RealtimeInputConfig): object {
  return { ...rest, automaticActivityDetection: detection && wireDetection(detection) };
}

export class LiveGenerativeModel extends AIModel {
  readonly generationConfig: LiveGenerationConfig;
  readonly tools: Tool[] | undefined;
  readonly toolConfig: ToolConfig | undefined;
  readonly systemInstruction: Content | undefined;

  constructor(
    ai: AI,
    params: LiveModelParams,
    private readonly connector: LiveConnector = connectSocket,
  ) {
    super(ai, params.model);
    this.generationConfig = params.generationConfig ?? {};
    this.tools = params.tools;
    this.toolConfig = params.toolConfig;
    this.systemInstruction = formatSystemInstruction(params.systemInstruction);
  }

  async connect(sessionResumption?: SessionResumptionConfig): Promise<LiveSession> {
    const { app, backend } = this.api;
    const {
      inputAudioTranscription,
      outputAudioTranscription,
      contextWindowCompression,
      realtimeInputConfig,
      ...generationConfig
    } = this.generationConfig;
    const setup = {
      model: `${backend.resourcePath(app.options.projectId)}/${this.model}`,
      generationConfig,
      tools: this.tools,
      toolConfig: this.toolConfig,
      systemInstruction: this.systemInstruction && wireContent(this.systemInstruction),
      inputAudioTranscription,
      outputAudioTranscription,
      contextWindowCompression,
      realtimeInputConfig: realtimeInputConfig && wireRealtimeInput(realtimeInputConfig),
    };
    return LiveSession.open(this.api, setup, sessionResumption, this.connector);
  }
}
