import { connect, type WebSocketConnection } from "websocket";
import { toFirebaseError } from "./error";

export interface FirebaseRequestInit {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}

export interface FirebaseResponse {
  status: number;
  ok: boolean;
  text: string;
}

export async function requestText(url: string, init?: FirebaseRequestInit): Promise<FirebaseResponse> {
  try {
    const response = await fetch(url, init);
    return { status: response.status, ok: response.ok, text: await response.text() };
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
