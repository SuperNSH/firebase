import { readFile, stat, writeFile } from "fs/promises";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import { nativeCall } from "../core/native";
import { lastComponent } from "./paths";
import { FILE_NOT_FOUND, INVALID_ARGUMENT, UNKNOWN } from "./wire";

export const MAX_READ_BYTES = 64 * 1024 * 1024;
export const MAX_WRITE_BYTES = 8 * 1024 * 1024;

export interface LocalFile {
  bytes: Uint8Array;
  contentType: string | null;
}

const CONTENT_TYPES: Record<string, string> = {
  css: "text/css",
  csv: "text/csv",
  gif: "image/gif",
  heic: "image/heic",
  html: "text/html",
  jpeg: "image/jpeg",
  jpg: "image/jpeg",
  json: "application/json",
  m4a: "audio/mp4",
  mov: "video/quicktime",
  mp3: "audio/mpeg",
  mp4: "video/mp4",
  pdf: "application/pdf",
  png: "image/png",
  svg: "image/svg+xml",
  txt: "text/plain",
  wav: "audio/wav",
  webm: "video/webm",
  webp: "image/webp",
  xml: "text/xml",
  zip: "application/zip",
};

const PLATFORM_CODES: string[] = [CODES.accessDenied, CODES.unavailable, CODES.quotaExceeded];

export function contentTypeOf(path: string): string | null {
  const name = lastComponent(path);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? null : (CONTENT_TYPES[name.slice(dot + 1).toLowerCase()] ?? null);
}

function localPath(path: string): string {
  return path.replace(/^file:\/\//, "");
}

function fileError(thrown: unknown): FirebaseError {
  const code = (thrown as { code?: unknown } | null)?.code;
  if (code === "ENOENT" || code === "EISDIR" || code === "ENOTDIR") {
    return new FirebaseError(FILE_NOT_FOUND, "there is no file at the path", code);
  }
  const error = toFirebaseError(thrown);
  if (PLATFORM_CODES.includes(error.code)) return error;
  return new FirebaseError(UNKNOWN, "the file could not be read or written", typeof code === "string" ? code : undefined);
}

export async function readLocalFile(path: string): Promise<LocalFile> {
  if (/^(content|ph):\/\//.test(path)) {
    const copy = await nativeCall("firebase.storage.copyUri", { uri: path });
    return { bytes: await readBytes(copy.path), contentType: copy.contentType ?? contentTypeOf(copy.path) };
  }
  return { bytes: await readBytes(localPath(path)), contentType: contentTypeOf(path) };
}

async function readBytes(path: string): Promise<Uint8Array> {
  const { size } = await stat(path).catch((thrown) => {
    throw fileError(thrown);
  });
  if (size > MAX_READ_BYTES) {
    throw new FirebaseError(INVALID_ARGUMENT, `a file over ${MAX_READ_BYTES} bytes cannot be read from TypeScript`);
  }
  return readFile(path).catch((thrown) => {
    throw fileError(thrown);
  });
}

export async function writeLocalFile(path: string, bytes: Uint8Array): Promise<void> {
  await writeFile(localPath(path), bytes).catch((thrown) => {
    throw fileError(thrown);
  });
}
