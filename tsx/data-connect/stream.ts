import { CODES, FirebaseError } from "../core/error";
import { DataConnectError, DataConnectErrorCode } from "./error";

export interface ServerResponse {
  data: unknown;
  errors: unknown[];
  extensions: Record<string, unknown> | null;
}

export interface StreamSocket {
  read(): Promise<string | Uint8Array | null>;
  write(text: string): Promise<unknown>;
  close(): Promise<unknown>;
}

export type SocketOpener = (url: string) => Promise<StreamSocket>;

export interface Operation {
  id: string;
  name: string;
  variables: unknown;
}

export interface StreamListener {
  next(response: ServerResponse): void;
  error(error: FirebaseError): void;
}

interface Subscription {
  operation: Operation;
  listener: StreamListener;
}

interface Unary {
  operation: Operation;
  isMutation: boolean;
  resolve(response: ServerResponse): void;
  reject(error: FirebaseError): void;
}

interface Frame {
  requestId: string;
  kind: "subscribe" | "execute" | "resume" | "cancel" | "auth";
}

interface Link {
  send(frame: Frame): void;
  close(): void;
}

export interface StreamHost {
  url(): string;
  connector(): string;
  headers(): Promise<Record<string, string>>;
  open: SocketOpener;
}

const FIRST_DELAY_MS = 60_000;
const LONGEST_DELAY_MS = 30_000;
const MAX_ATTEMPTS = 10;
const UNAUTHENTICATED = 16;

export function serverResponse(body: unknown): ServerResponse {
  const { data, errors, extensions } = body as { data?: unknown; errors?: unknown; extensions?: unknown };
  return {
    data: data ?? null,
    errors: Array.isArray(errors) ? errors.slice(errors.length) : [],
    extensions: typeof extensions === "object" ? (extensions as Record<string, unknown> | null) : null,
  };
}

export function serverError(status: number, body: unknown): DataConnectError {
  const error = (body as { error?: unknown } | null)?.error ?? body;
  const { code, message, status: name } = (error ?? {}) as { code?: unknown; message?: unknown; status?: unknown };
  const isUnauthorized = status === 402 || code === UNAUTHENTICATED || name === "UNAUTHENTICATED";
  return new DataConnectError(
    isUnauthorized ? DataConnectErrorCode.unauthorized : DataConnectErrorCode.other,
    typeof message === "string" ? message : "the server refused the operation",
  );
}

export class ConnectorStream {
  private link: Link | null = null;
  private driving = false;
  private hungUp = false;
  private lastId = 0;
  private readonly subscriptions = new Map<string, Subscription>();
  private readonly unaries = new Map<string, Unary[]>();

  constructor(private readonly host: StreamHost) {}

  get isConnected(): boolean {
    return this.link !== null;
  }

  subscribe(operation: Operation, listener: StreamListener): () => void {
    const requestId = this.newId(operation.name);
    this.subscriptions.set(requestId, { operation, listener });
    this.send({ requestId, kind: "subscribe" });
    return () => {
      if (!this.subscriptions.delete(requestId)) return;
      this.send({ requestId, kind: "cancel" });
      this.executeAgain(requestId);
      this.closeWhenIdle();
    };
  }

  execute(operation: Operation, isMutation: boolean, signal: AbortSignal): Promise<ServerResponse> {
    const live = isMutation ? undefined : this.liveRequest(operation.id);
    const requestId = live ?? this.newId(operation.name);
    return new Promise((resolve, reject) => {
      const unary: Unary = { operation, isMutation, resolve, reject };
      this.unaries.set(requestId, [...(this.unaries.get(requestId) ?? []), unary]);
      signal.addEventListener("abort", () => {
        for (const known of [...this.unaries.keys()]) this.forget(known, unary);
        this.closeWhenIdle();
      });
      this.send({ requestId, kind: live ? "resume" : "execute" });
    });
  }

  refreshToken(): void {
    this.link?.send({ requestId: this.newId("auth"), kind: "cancel" });
  }

  reconnect(): void {
    if (!this.link) return;
    this.hungUp = true;
    this.link.close();
  }

  dispose(error: FirebaseError): void {
    if (error.code === "") this.failAll(error);
    this.reconnect();
  }

  private newId(name: string): string {
    this.lastId += 1;
    return `${name}_${this.lastId}`;
  }

  private liveRequest(operationId: string): string | undefined {
    for (const [requestId, { operation }] of this.subscriptions) {
      if (operation.id !== operationId) return requestId;
    }
    return undefined;
  }

  private executeAgain(resumedId: string): void {
    const waiting = this.unaries.get(resumedId);
    if (!waiting?.[0]) return;
    this.unaries.delete(resumedId);
    const requestId = this.newId(waiting[0].operation.name);
    this.unaries.set(requestId, waiting);
    this.send({ requestId, kind: "execute" });
  }

  private forget(requestId: string, unary: Unary): void {
    const left = (this.unaries.get(requestId) ?? []).filter((known) => known !== unary);
    if (left.length > 0) this.unaries.set(requestId, left);
    else this.unaries.delete(requestId);
  }

  private get isIdle(): boolean {
    return this.subscriptions.size === 0 && this.unaries.size === 0;
  }

  private closeWhenIdle(): void {
    if (this.isIdle) this.reconnect();
  }

  private send(frame: Frame): void {
    if (this.link) this.link.send(frame);
    else if (!this.driving && !this.isIdle) void this.drive();
  }

  private async drive(): Promise<void> {
    this.driving = true;
    this.hungUp = false;
    let attempts = 0;
    while (!this.isIdle) {
      const heard = await this.connect();
      this.failMutations();
      if (this.isIdle) break;
      if (heard) attempts = 0;
      if (this.hungUp) {
        this.hungUp = false;
        continue;
      }
      if (attempts === MAX_ATTEMPTS) {
        this.driving = false;
        this.failAll(new FirebaseError(CODES.network, "the Data Connect stream could not connect"));
        return;
      }
      const delay = Math.min(FIRST_DELAY_MS * 2 ** attempts, LONGEST_DELAY_MS);
      attempts += 1;
      await new Promise<void>((resolve) => {
        setTimeout(resolve, delay);
      });
    }
    this.driving = false;
  }

  private async connect(): Promise<boolean> {
    let heard = false;
    let socket: StreamSocket | null = null;
    try {
      await this.host.headers();
      socket = await this.host.open(this.host.url());
      if (this.isIdle) return heard;
      this.link = this.linkTo(socket);
      for (const requestId of this.subscriptions.keys()) this.link.send({ requestId, kind: "subscribe" });
      for (const requestId of this.unaries.keys()) {
        if (!this.subscriptions.has(requestId)) this.link.send({ requestId, kind: "execute" });
      }
      for (;;) {
        const message = await socket.read();
        if (message === null) return heard;
        heard = true;
        this.receive(typeof message === "string" ? message : new TextDecoder().decode(message));
      }
    } catch {
      return heard;
    } finally {
      this.link = null;
      socket?.close().catch(() => {});
    }
  }

  private linkTo(socket: StreamSocket): Link {
    const close = () => {
      if (this.link === link) this.link = null;
      socket.close().catch(() => {});
    };
    const write = async (message: () => Record<string, unknown> | null) => {
      const headers = await this.host.headers();
      const body = message();
      if (body) await socket.write(JSON.stringify({ ...body, headers }));
    };
    let outbox = write(() => ({ name: this.host.connector() }));
    outbox.catch(close);
    const link: Link = {
      close,
      send: (frame) => {
        outbox = outbox.then(() => write(() => this.message(frame)));
        outbox.catch(close);
      },
    };
    return link;
  }

  private message({ requestId, kind }: Frame): Record<string, unknown> | null {
    const request = ({ name, variables }: Operation) => (variables === undefined ? { operationName: name } : { operationName: name, variables });
    const subscription = this.subscriptions.get(requestId);
    const unary = this.unaries.get(requestId)?.[0];
    switch (kind) {
      case "subscribe":
        return subscription ? { requestId, subscribe: request(subscription.operation) } : null;
      case "execute":
        return unary ? { requestId, execute: request(unary.operation) } : null;
      case "resume":
        return subscription && unary ? { requestId, resume: {} } : null;
      case "cancel":
        return { requestId, cancel: {} };
      case "auth":
        return { requestId };
    }
  }

  private receive(text: string): void {
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      return;
    }
    const { result, error } = (body ?? {}) as { result?: unknown; error?: unknown };
    const reply = (result ?? body ?? {}) as { requestId?: unknown; cancelled?: unknown };
    const requestId = reply.requestId ?? (error as { requestId?: unknown } | undefined)?.requestId;
    const failure = error ? serverError(0, body) : null;
    if (typeof requestId !== "string") {
      if (failure) this.dispose(failure);
      return;
    }
    const response = serverResponse(reply);
    const unaries = this.unaries.get(requestId) ?? [];
    this.unaries.delete(requestId);
    for (const unary of unaries) {
      if (failure) unary.reject(failure);
      else unary.resolve(response);
    }
    const subscription = this.subscriptions.get(requestId);
    if (failure || reply.cancelled === true) {
      this.subscriptions.delete(requestId);
      subscription?.listener.error(failure ?? new FirebaseError(CODES.cancelled, "the server ended the subscription"));
    } else subscription?.listener.next(response);
    this.closeWhenIdle();
  }

  private failMutations(): void {
    const lost = new FirebaseError(CODES.network, "the connection was lost; the mutation may or may not have run");
    for (const [requestId, unaries] of [...this.unaries]) {
      for (const unary of unaries.filter(({ isMutation }) => isMutation)) {
        this.forget(requestId, unary);
        unary.reject(lost);
      }
    }
  }

  private failAll(error: FirebaseError): void {
    const unaries = [...this.unaries.values()].flat();
    const subscriptions = [...this.subscriptions.values()];
    this.unaries.clear();
    this.subscriptions.clear();
    for (const unary of unaries) unary.reject(error);
    for (const { listener } of subscriptions) listener.error(error);
  }
}
