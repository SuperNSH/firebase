import { FirebaseError } from "../core/error";
import { type FirebaseOptions, serviceUrl } from "../core/options";
import { lastComponent } from "./paths";

export const CHUNK_SIZE = 256 * 1024;
export const MAX_CHUNK_SIZE = 16 * 1024 * 1024;

export const CANCELED = "storage/canceled";
export const UNKNOWN = "storage/unknown";
export const OBJECT_NOT_FOUND = "storage/object-not-found";
export const QUOTA_EXCEEDED = "storage/quota-exceeded";
export const UNAUTHENTICATED = "storage/unauthenticated";
export const UNAUTHORIZED = "storage/unauthorized";
export const RETRY_LIMIT_EXCEEDED = "storage/retry-limit-exceeded";
export const NO_DOWNLOAD_TOKEN = "storage/no-download-token";
export const NO_DEFAULT_BUCKET = "storage/no-default-bucket";
export const SERVER_FILE_WRONG_SIZE = "storage/server-file-wrong-size";
export const BUCKET_NOT_FOUND = "storage/bucket-not-found";
export const PROJECT_NOT_FOUND = "storage/project-not-found";
export const UNAUTHORIZED_APP = "storage/unauthorized-app";
export const INVALID_CHECKSUM = "storage/invalid-checksum";
export const INVALID_URL = "storage/invalid-url";
export const INVALID_ARGUMENT = "storage/invalid-argument";
export const CANNOT_SLICE_BLOB = "storage/cannot-slice-blob";
export const FILE_NOT_FOUND = "storage/file-not-found";

export function encodeComponent(text: string): string {
  return encodeURIComponent(text);
}

export function origin(options: FirebaseOptions): string {
  if (!options.emulator?.storage && !options.storageBucket) {
    throw new FirebaseError(NO_DEFAULT_BUCKET, "FirebaseOptions.storageBucket is empty");
  }
  return serviceUrl(options, "storage");
}

export function objectsBase(originUrl: string, bucket: string): string {
  return `${originUrl}/v0/b/${encodeComponent(bucket)}/o`;
}

export function objectUrl(objectsBase: string, path: string): string {
  return `${objectsBase}/${encodeComponent(path)}`;
}

export function startUrl(objectsBase: string, path: string): string {
  return `${objectsBase}?name=${encodeComponent(path)}`;
}

export interface ObjectMetadata {
  bucket?: string;
  generation?: string;
  metageneration?: string;
  fullPath: string;
  name: string;
  size?: number;
  timeCreated?: string;
  updated?: string;
  md5Hash?: string;
  cacheControl?: string;
  contentDisposition?: string;
  contentEncoding?: string;
  contentLanguage?: string;
  contentType?: string;
  customMetadata?: Record<string, string>;
  downloadTokens?: string;
}

export interface SettableMetadata {
  cacheControl?: string | null;
  contentDisposition?: string | null;
  contentEncoding?: string | null;
  contentLanguage?: string | null;
  contentType?: string | null;
  md5Hash?: string | null;
  customMetadata?: Record<string, string> | null;
}

export function downloadUrlFromMetadata(
  metadata: ObjectMetadata,
  originUrl: string,
): string | null {
  const token = metadata.downloadTokens?.split(",")[0];
  if (!token) return null;
  return (
    `${originUrl}/v0/b/${encodeComponent(metadata.bucket ?? "")}/o/` +
    `${encodeComponent(metadata.fullPath)}?alt=media&token=${encodeComponent(token)}`
  );
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
}

export function parseObjectMetadata(document: unknown): ObjectMetadata {
  const json = record(document);
  const string = (key: string): string | undefined =>
    typeof json[key] === "string" ? (json[key] as string) : undefined;
  const fullPath = string("name") ?? "";
  const rawSize = json["size"];
  const size =
    typeof rawSize === "number"
      ? rawSize
      : typeof rawSize === "string" && rawSize !== ""
        ? Number(rawSize)
        : undefined;
  const custom = json["metadata"];
  const customMetadata =
    custom && typeof custom === "object" && !Array.isArray(custom)
      ? (Object.fromEntries(
          Object.entries(custom as Record<string, unknown>).filter(
            ([, value]) => typeof value === "string",
          ),
        ) as Record<string, string>)
      : undefined;
  return {
    bucket: string("bucket"),
    generation: string("generation"),
    metageneration: string("metageneration"),
    fullPath,
    name: lastComponent(fullPath),
    size: Number.isFinite(size) ? size : undefined,
    timeCreated: string("timeCreated"),
    updated: string("updated"),
    md5Hash: string("md5Hash"),
    cacheControl: string("cacheControl"),
    contentDisposition: string("contentDisposition"),
    contentEncoding: string("contentEncoding"),
    contentLanguage: string("contentLanguage"),
    contentType: string("contentType"),
    customMetadata,
    downloadTokens: string("downloadTokens"),
  };
}

export function settableResource(metadata: SettableMetadata): Record<string, unknown> {
  const resource: Record<string, unknown> = {};
  for (const key of [
    "cacheControl",
    "contentDisposition",
    "contentEncoding",
    "contentLanguage",
    "contentType",
    "md5Hash",
  ] as const) {
    const value = metadata[key];
    if (value !== undefined) resource[key] = value;
  }
  if (metadata.customMetadata !== undefined) {
    resource["metadata"] = metadata.customMetadata === null ? null : { ...metadata.customMetadata };
  }
  return resource;
}

export interface ListResult {
  prefixes: string[];
  items: string[];
  nextPageToken: string | null;
}

export function parseListResult(document: unknown): ListResult {
  const json = record(document);
  const items = Array.isArray(json["items"]) ? (json["items"] as unknown[]) : [];
  const prefixes = Array.isArray(json["prefixes"]) ? (json["prefixes"] as unknown[]) : [];
  const token = json["nextPageToken"];
  return {
    prefixes: prefixes.filter((value): value is string => typeof value === "string"),
    items: items
      .map((item) => record(item)["name"])
      .filter((name): name is string => typeof name === "string"),
    nextPageToken: typeof token === "string" ? token : null,
  };
}

function serverMessage(body: string): string {
  try {
    const error = record(JSON.parse(body))["error"];
    if (typeof error === "string") return error;
    const message = record(error)["message"];
    return typeof message === "string" ? message : "";
  } catch {
    return "";
  }
}

function statusCode(status: number, message: string): string {
  switch (status) {
    case 400:
      return /md5|checksum|crc32c/i.test(message) ? INVALID_CHECKSUM : UNKNOWN;
    case 401:
      return /app check/i.test(message) ? UNAUTHORIZED_APP : UNAUTHENTICATED;
    case 402:
      return QUOTA_EXCEEDED;
    case 403:
      return UNAUTHORIZED;
    case 404:
      if (/\bbucket\b/i.test(message)) return BUCKET_NOT_FOUND;
      return /\bproject\b/i.test(message) ? PROJECT_NOT_FOUND : OBJECT_NOT_FOUND;
    case 409:
      return INVALID_CHECKSUM;
    default:
      return UNKNOWN;
  }
}

export function describeStatus(status: number, path: string, body: string): { code: string; message: string } {
  const detail = serverMessage(body);
  return {
    code: statusCode(status, detail),
    message: detail ? `${status} on ${path}: ${detail}` : `${status} on ${path}`,
  };
}

export function mapStatusError(status: number, path: string, body: string): FirebaseError {
  const { code, message } = describeStatus(status, path, body);
  return new FirebaseError(code, message);
}
