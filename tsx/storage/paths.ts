import { FirebaseError } from "../core/error";
import { INVALID_ARGUMENT, INVALID_URL } from "./wire";

export interface ObjectLocation {
  bucket: string;
  path: string;
}

const FIREBASE_HOST = "firebasestorage.googleapis.com";
const CLOUD_HOSTS = ["storage.googleapis.com", "storage.cloud.google.com"];

export function cleanPath(path: string): string {
  return path
    .split("/")
    .filter((part) => part.length > 0)
    .join("/");
}

export function childPath(parent: string, child: string): string {
  return cleanPath(`${parent}/${child}`);
}

export function parentPath(path: string): string | null {
  if (path === "") return null;
  return path.slice(0, Math.max(path.lastIndexOf("/"), 0));
}

export function lastComponent(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

export function isUrl(text: string): boolean {
  return /^[A-Za-z]+:\/\//.test(text);
}

export function bucketName(bucketUrl: string): string {
  const name = bucketUrl.replace(/^gs:\/\//i, "").replace(/\/+$/, "");
  if (!/^[A-Za-z0-9._-]+$/.test(name)) {
    throw new FirebaseError(INVALID_ARGUMENT, "a bucket is a name or gs://name, without a path");
  }
  return name;
}

function hostOf(url: string): string {
  return /^https?:\/\/([^/?#]+)/i.exec(url)?.[1]?.toLowerCase() ?? "";
}

function invalidUrl(): FirebaseError {
  return new FirebaseError(INVALID_URL, "the URL names no Cloud Storage object");
}

function decoded(path: string): string {
  try {
    return cleanPath(decodeURIComponent(path));
  } catch {
    throw invalidUrl();
  }
}

export function locationOf(url: string, originUrl: string): ObjectLocation {
  const gs = /^gs:\/\/([A-Za-z0-9._-]+)(?:\/(.*))?$/i.exec(url);
  if (gs) return { bucket: gs[1]!, path: cleanPath(gs[2] ?? "") };
  const host = hostOf(url);
  const rest = /^https?:\/\/[^/?#]+\/([^?#]*)/i.exec(url)?.[1] ?? "";
  if (host !== "" && (host === FIREBASE_HOST || host === hostOf(originUrl))) {
    const object = /^v[A-Za-z0-9_]+\/b\/([A-Za-z0-9._-]+)\/o(?:\/(.*))?$/.exec(rest);
    if (object) return { bucket: object[1]!, path: decoded(object[2] ?? "") };
  }
  if (CLOUD_HOSTS.includes(host)) {
    const object = /^([A-Za-z0-9._-]+)(?:\/(.*))?$/.exec(rest);
    if (object) return { bucket: object[1]!, path: decoded(object[2] ?? "") };
  }
  throw invalidUrl();
}
