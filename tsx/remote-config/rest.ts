import { appInfo, locale, localeSettings, platform } from "nsh";
import { FirebaseError, requestText, SDK_VERSION } from "../core";
import type { FirebaseApp } from "../core";
import { getInstallations } from "../installations";
import { RC_CODES } from "./codes";
import type { FetchResponse } from "./types";

export const DEFAULT_NAMESPACE = "firebase";

export interface FetchRequest {
  eTag: string | null;
  signals: Record<string, string>;
  signal: AbortSignal;
}

export interface FetchReply {
  response: FetchResponse;
  retryAfterMs: number;
}

export async function googleHeaders(app: FirebaseApp): Promise<Record<string, string>> {
  const headers = await app.requestHeaders();
  delete headers["X-Firebase-AppCheck"];
  return { ...headers, "Content-Type": "application/json", Accept: "application/json" };
}

export function namespaceUrl(app: FirebaseApp, service: "remoteConfig" | "remoteConfigRealtime", namespace: string, verb: string): string {
  const { projectId, apiKey } = app.options;
  const path = `v1/projects/${projectId}/namespaces/${encodeURIComponent(namespace)}:${verb}`;
  return `${app.serviceUrl(service)}/${path}?key=${encodeURIComponent(apiKey)}`;
}

function deviceFields(): Record<string, string> {
  const language = locale();
  const region = language.split("-").slice(1).find((part) => part.length !== 4);
  const { id, version, build } = appInfo();
  return {
    language_code: language,
    time_zone: localeSettings().timeZone,
    ...(region ? { country_code: region } : {}),
    ...(version ? { app_version: version } : {}),
    ...(build === null ? {} : { app_build: String(build) }),
    ...(id ? { package_name: id } : {}),
    ...(platform.version === "0.0" ? {} : { platform_version: platform.version }),
  };
}

export async function fetchOverRest(app: FirebaseApp, namespace: string, request: FetchRequest): Promise<FetchReply> {
  const installations = getInstallations(app);
  const id = await installations.getId();
  const token = await installations.getToken();
  const { status, text, headers = {} } = await requestText(namespaceUrl(app, "remoteConfig", namespace, "fetch"), {
    method: "POST",
    headers: { ...(await googleHeaders(app)), "If-None-Match": request.eTag ?? "*" },
    body: JSON.stringify({
      sdk_version: SDK_VERSION,
      app_instance_id: id,
      app_instance_id_token: token,
      app_id: app.options.appId,
      ...deviceFields(),
      ...(Object.keys(request.signals).length > 0 ? { custom_signals: request.signals } : {}),
    }),
    signal: request.signal,
  });
  const retryAfter = Number(headers["retry-after"]);
  return {
    response: status === 200 ? parseFetchBody(text, headers.etag) : { status },
    retryAfterMs: Number.isFinite(retryAfter) ? retryAfter * 1000 : 0,
  };
}

export function parseFetchBody(text: string, eTag: string | undefined): FetchResponse {
  let body: Record<string, unknown> | null;
  try {
    body = JSON.parse(text);
  } catch {
    body = null;
  }
  if (typeof body !== "object" || body === null) {
    throw new FirebaseError(RC_CODES.fetchFailed, "the Remote Config reply is not JSON");
  }
  const { state, entries, templateVersion, experimentDescriptions, rolloutMetadata } = body;
  if (state === "INSTANCE_STATE_UNSPECIFIED") return { status: 500 };
  if (state === "NO_CHANGE") return { status: 304 };
  const empty = state === "NO_TEMPLATE" || state === "EMPTY_CONFIG";
  const version = Number(templateVersion);
  return {
    status: 200,
    eTag,
    config: empty ? {} : ((entries ?? {}) as Record<string, string>),
    templateVersion: Number.isFinite(version) ? version : 0,
    experiments: empty ? [] : ((experimentDescriptions ?? []) as FetchResponse["experiments"]),
    rollouts: empty ? [] : ((rolloutMetadata ?? []) as FetchResponse["rollouts"]),
  };
}
