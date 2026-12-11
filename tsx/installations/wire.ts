import { FirebaseError, joinUrl, SDK_VERSION as VERSION } from "../core";
import { INSTALLATIONS_CODES } from "./error";
import type { StoredInstallation } from "./store";

export const INSTALLATIONS_API_URL = "https://firebaseinstallations.googleapis.com/v1";
export const INTERNAL_AUTH_VERSION = "FIS_v2";
export const SDK_VERSION = `w:${VERSION}`;

export const GET_ID = "firebase.installations.getId";
export const GET_TOKEN = "firebase.installations.getToken";
export const DELETE = "firebase.installations.delete";
export const ID_CHANGED = "firebase.installations.idChanged";

export interface AuthToken {
  token: string;
  expiresInMs: number;
}

export function installationsEndpoint(projectId: string): string {
  return joinUrl(INSTALLATIONS_API_URL, `projects/${projectId}/installations`);
}

export interface WireRequest {
  url: string;
  headers: Record<string, string>;
  body: string;
}

export function registerRequest(
  projectId: string,
  apiKey: string,
  appId: string,
  fid: string,
): WireRequest {
  requireConfig(apiKey, appId);
  return {
    url: installationsEndpoint(projectId),
    headers: baseHeaders(apiKey),
    body: JSON.stringify({
      fid,
      authVersion: INTERNAL_AUTH_VERSION,
      appId,
      sdkVersion: SDK_VERSION,
    }),
  };
}

export function tokenRequest(
  projectId: string,
  apiKey: string,
  appId: string,
  fid: string,
  refreshToken: string,
): WireRequest {
  requireConfig(apiKey, appId);
  return {
    url: joinUrl(installationsEndpoint(projectId), `${fid}/authTokens:generate`),
    headers: {
      ...baseHeaders(apiKey),
      Authorization: `${INTERNAL_AUTH_VERSION} ${refreshToken}`,
    },
    body: JSON.stringify({
      installation: { sdkVersion: SDK_VERSION, appId },
    }),
  };
}

export function deleteRequest(
  projectId: string,
  apiKey: string,
  appId: string,
  fid: string,
  refreshToken: string,
): WireRequest {
  requireConfig(apiKey, appId);
  return {
    url: joinUrl(installationsEndpoint(projectId), fid),
    headers: {
      ...baseHeaders(apiKey),
      Authorization: `${INTERNAL_AUTH_VERSION} ${refreshToken}`,
    },
    body: "",
  };
}

function baseHeaders(apiKey: string): Record<string, string> {
  return {
    "Content-Type": "application/json",
    Accept: "application/json",
    "x-goog-api-key": apiKey,
  };
}

function requireConfig(apiKey: string, appId: string): void {
  if (apiKey === "" || appId === "") {
    throw new FirebaseError(
      INSTALLATIONS_CODES.missingAppConfig,
      "the app options need a non-empty apiKey and appId",
    );
  }
}

export interface RegisterReply {
  stored: StoredInstallation;
  auth: AuthToken;
}

export function parseRegisterReply(body: string, requestedFid: string): RegisterReply {
  const reply = parseJson(body);
  const refreshToken = string(reply, "refreshToken");
  if (refreshToken === null) throw missing("refreshToken");
  const authToken = reply.authToken;
  if (authToken === null || typeof authToken !== "object") {
    throw missing("authToken");
  }
  const fid = string(reply, "fid") ?? requestedFid;
  return {
    stored: { fid, refreshToken },
    auth: parseAuthToken(authToken as Record<string, unknown>),
  };
}

export function parseTokenReply(body: string): AuthToken {
  return parseAuthToken(parseJson(body));
}

function parseAuthToken(value: Record<string, unknown>): AuthToken {
  const token = typeof value.token === "string" ? value.token : null;
  if (token === null) throw missing("authToken.token");
  const text = typeof value.expiresIn === "string" ? value.expiresIn : null;
  const expiresInMs =
    text !== null && text.endsWith("s") && /^\d+$/.test(text.slice(0, -1))
      ? Number(text.slice(0, -1)) * 1000
      : null;
  if (expiresInMs === null) throw missing("authToken.expiresIn (seconds with an s suffix)");
  return { token, expiresInMs };
}

function parseJson(body: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    throw new FirebaseError(INSTALLATIONS_CODES.invalidResponse, "the reply is not JSON");
  }
  if (parsed === null || typeof parsed !== "object") {
    throw new FirebaseError(INSTALLATIONS_CODES.invalidResponse, "the reply is not JSON");
  }
  return parsed as Record<string, unknown>;
}

function string(record: Record<string, unknown>, name: string): string | null {
  const value = record[name];
  return typeof value === "string" ? value : null;
}

function missing(field: string): FirebaseError {
  return new FirebaseError(
    INSTALLATIONS_CODES.invalidResponse,
    `the reply has no usable ${field}`,
  );
}
