import { connect, type WebSocketConnection } from "websocket";
import { withDeadline, type CallOptions } from "./deadline";
import { toFirebaseError } from "./error";

const DEFAULT_TIMEOUT_MS = 600_000;

export interface FirebaseRequestInit extends CallOptions {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}

export interface FirebaseResponse {
  status: number;
  ok: boolean;
  text: string;
  headers?: Record<string, string>;
}

export async function requestText(url: string, init: FirebaseRequestInit = {}): Promise<FirebaseResponse> {
  const { timeoutMs, signal, ...request } = init;
  try {
    return await withDeadline("the request", timeoutMs ?? DEFAULT_TIMEOUT_MS, signal, async (abort) => {
      const response = await fetch(url, { ...request, signal: abort });
      const headers: Record<string, string> = {};
      response.headers.forEach((value, name) => {
        headers[name.toLowerCase()] = value;
      });
      return { status: response.status, ok: response.ok, text: await response.text(), headers };
    });
  } catch (error) {
    throw toFirebaseError(error);
  }
}

export async function connectSocket(
  url: string,
  headers?: Record<string, string>,
): Promise<WebSocketConnection> {
  try {
    return await connect(url, headers ? { headers } : null);
  } catch (error) {
    throw toFirebaseError(error);
  }
}

export function joinUrl(base: string, path: string): string {
  return `${base.replace(/\/+$/, "")}/${path.replace(/^\/+/, "")}`;
}
