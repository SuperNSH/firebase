import { joinUrl } from "../core";
import { invalidResponse } from "./error";

export const APP_CHECK_BASE = "https://firebaseappcheck.googleapis.com/v1";

export interface Exchange {
  method: "exchangeDebugToken" | "exchangeRecaptchaV3Token" | "exchangeRecaptchaEnterpriseToken";
  body: Record<string, string>;
}

export function exchangeUrl(
  base: string,
  method: Exchange["method"],
  projectId: string,
  appId: string,
  apiKey: string,
): string {
  return `${joinUrl(base, `projects/${projectId}/apps/${appId}:${method}`)}?key=${apiKey}`;
}

export function exchangeDebugTokenUrl(
  base: string,
  projectId: string,
  appId: string,
  apiKey: string,
): string {
  return exchangeUrl(base, "exchangeDebugToken", projectId, appId, apiKey);
}

export function exchangeBody(exchange: Exchange, limitedUse: boolean): string {
  return JSON.stringify(limitedUse ? { ...exchange.body, limited_use: true } : exchange.body);
}

export function debugExchange(debugToken: string): Exchange {
  return { method: "exchangeDebugToken", body: { debug_token: debugToken } };
}

export function recaptchaExchange(token: string, enterprise: boolean): Exchange {
  return enterprise
    ? { method: "exchangeRecaptchaEnterpriseToken", body: { recaptcha_enterprise_token: token } }
    : { method: "exchangeRecaptchaV3Token", body: { recaptcha_v3_token: token } };
}

export interface TokenReply {
  token: string;
  ttlMs: number;
}

export function parseTokenReply(text: string): TokenReply {
  let reply: unknown;
  try {
    reply = JSON.parse(text);
  } catch {
    throw invalidResponse("the reply is not JSON");
  }
  const record = reply as { token?: unknown; ttl?: unknown } | null;
  if (typeof record?.token !== "string") {
    throw invalidResponse("the reply has no token");
  }
  if (typeof record.ttl !== "string") {
    throw invalidResponse('the reply has no ttl (a Protobuf Duration like "1800s")');
  }
  const ttlMs = parseTtlMs(record.ttl);
  if (ttlMs === null) {
    throw invalidResponse('the reply has no usable ttl (a Protobuf Duration like "1800s")');
  }
  return { token: record.token, ttlMs };
}

export function parseTtlMs(ttl: string): number | null {
  if (!ttl.endsWith("s")) return null;
  const secs = ttl.slice(0, -1);
  if (secs === "" || !/^[0-9.]+$/.test(secs)) return null;
  const value = Number(secs);
  if (!Number.isFinite(value) || value < 0) return null;
  return value * 1000;
}
