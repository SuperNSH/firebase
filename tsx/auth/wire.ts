import { FirebaseError } from "../core/error";
import { joinUrl } from "../core/http";
import { AUTH_CODES } from "./error";

export const IDENTITY_TOOLKIT = "identitytoolkit.googleapis.com/v1";
export const SECURE_TOKEN_TOKEN = "securetoken.googleapis.com/v1/token";

export interface WireSession {
  idToken: string;
  refreshToken: string;
  expiresInSecs: number;
  localId: string | null;
  email: string | null;
}

export function identityUrl(base: string, apiKey: string, operation: string): string {
  return `${joinUrl(base, `${IDENTITY_TOOLKIT}/${operation}`)}?key=${apiKey}`;
}

export function refreshUrl(base: string, apiKey: string): string {
  return `${joinUrl(base, SECURE_TOKEN_TOKEN)}?key=${apiKey}`;
}

export function formEncode(value: string): string {
  const unreserved = /[A-Za-z0-9\-_.~]/;
  let out = "";
  for (const char of value) {
    if (unreserved.test(char)) {
      out += char;
    } else {
      for (const byte of new TextEncoder().encode(char)) {
        out += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
      }
    }
  }
  return out;
}

export function refreshFormBody(refreshToken: string): string {
  return `grant_type=refresh_token&refresh_token=${formEncode(refreshToken)}`;
}

export type Reply = Record<string, unknown>;

export function parseReply(body: string): Reply {
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    throw new FirebaseError(AUTH_CODES.invalidResponse, "the reply is not JSON");
  }
  if (parsed === null || typeof parsed !== "object") {
    throw missing("idToken");
  }
  return parsed as Reply;
}

export function textOf(reply: Reply, name: string): string | null {
  const value = reply[name];
  return typeof value === "string" && value !== "" ? value : null;
}

export function listOf(reply: Reply, name: string): Reply[] {
  const value = reply[name];
  return Array.isArray(value) ? value.filter((item) => typeof item === "object" && item !== null) : [];
}

export function parseSession(reply: Reply, acceptAccessToken = false): WireSession {
  const string = (names: string[]): string | undefined => {
    for (const name of names) {
      const value = reply[name];
      if (typeof value === "string") return value;
    }
    return undefined;
  };
  const idToken =
    string(["idToken", "id_token"]) ??
    (acceptAccessToken ? string(["access_token"]) : undefined);
  if (idToken === undefined) {
    throw missing("idToken");
  }
  const expiresIn = string(["expiresIn", "expires_in"]);
  const expiresInSecs = expiresIn === undefined ? lifetimeOf(idToken) : (u64FromStr(expiresIn) ?? NaN);
  if (Number.isNaN(expiresInSecs)) {
    throw missing("expiresIn (a number-as-string)");
  }
  return {
    idToken,
    refreshToken: string(["refreshToken", "refresh_token"]) ?? "",
    expiresInSecs,
    localId: string(["localId", "local_id"]) ?? null,
    email: string(["email"]) ?? null,
  };
}

function missing(field: string): FirebaseError {
  return new FirebaseError(AUTH_CODES.invalidResponse, `the reply has no usable ${field}`);
}

const U64_MAX_DIGITS = "18446744073709551615";

function u64FromStr(text: string): number | null {
  const digits = text.startsWith("+") ? text.slice(1) : text;
  if (!/^\d+$/.test(digits)) return null;
  if (
    digits.length > U64_MAX_DIGITS.length ||
    (digits.length === U64_MAX_DIGITS.length && digits > U64_MAX_DIGITS)
  ) {
    return null;
  }
  return Number(text);
}

function lifetimeOf(idToken: string): number {
  const { exp, iat } = claimsOf(idToken) ?? {};
  return typeof exp === "number" && typeof iat === "number" ? Math.max(0, exp - iat) : NaN;
}

export function uidFromIdToken(idToken: string): string | null {
  const claims = claimsOf(idToken);
  const uid = claims?.sub ?? claims?.user_id;
  return typeof uid === "string" ? uid : null;
}

export function claimsOf(idToken: string): Record<string, unknown> | null {
  const payload = idToken.split(".")[1];
  if (payload === undefined) return null;
  const bytes = base64UrlDecode(payload);
  if (bytes === null) return null;
  try {
    const claims: unknown = JSON.parse(new TextDecoder().decode(bytes));
    return typeof claims === "object" && claims !== null ? (claims as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

function base64UrlDecode(input: string): Uint8Array | null {
  const out: number[] = [];
  let bits = 0;
  let pending = 0;
  for (const char of input) {
    let value: number;
    if (char >= "A" && char <= "Z") value = char.charCodeAt(0) - 65;
    else if (char >= "a" && char <= "z") value = char.charCodeAt(0) - 71;
    else if (char >= "0" && char <= "9") value = char.charCodeAt(0) + 4;
    else if (char === "-") value = 62;
    else if (char === "_") value = 63;
    else if (char === "=") break;
    else return null;
    bits = (bits << 6) | value;
    pending += 6;
    if (pending >= 8) {
      pending -= 8;
      out.push((bits >> pending) & 0xff);
    }
  }
  return new Uint8Array(out);
}