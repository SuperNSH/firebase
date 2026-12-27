import { readFile, rename, stat, unlink, writeFile } from "fs/promises";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import { log } from "../core/log";
import { nativeCall, nativeFiles, type NativeFiles } from "../core/native";
import { lastComponent } from "./paths";
import { bytesSource, type UploadSource } from "./upload";
import { CANNOT_SLICE_BLOB, FILE_NOT_FOUND, INVALID_ARGUMENT, MAX_CHUNK_SIZE, UNKNOWN } from "./wire";

export const MAX_READ_BYTES = 64 * 1024 * 1024;
export const MAX_WRITE_BYTES = 8 * 1024 * 1024;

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

export async function openLocalFile(path: string): Promise<UploadSource> {
  if (!/^(content|ph):\/\//.test(path)) return openPath(localPath(path), contentTypeOf(path));
  const copy = await nativeCall("firebase.storage.copyUri", { uri: path });
  const release = async () => {
    const files = nativeFiles();
    const removed = files?.removeCopy ? files.removeCopy(copy.path) : unlink(copy.path);
    await removed.catch(() => log("debug", "storage", "the copy of a picked file could not be deleted"));
  };
  return { ...(await openPath(copy.path, copy.contentType ?? contentTypeOf(copy.path))), release };
}

async function openPath(path: string, contentType: string | null): Promise<UploadSource> {
  const about = await stat(path).catch((thrown) => {
    throw fileError(thrown);
  });
  const { size } = about;
  const files = nativeFiles();
  if (files && !about.isDirectory()) {
    return { size, contentType, slice: (start, end) => readRange(files, path, start, end) };
  }
  if (size > MAX_READ_BYTES) {
    throw new FirebaseError(INVALID_ARGUMENT, `a file over ${MAX_READ_BYTES} bytes needs the native module to be read`);
  }
  const bytes = await readFile(path).catch((thrown) => {
    throw fileError(thrown);
  });
  return bytesSource(bytes, contentType);
}

async function readRange(files: NativeFiles, path: string, start: number, end: number): Promise<Uint8Array> {
  const bytes = new Uint8Array(end - start);
  let filled = 0;
  while (filled < bytes.length) {
    const length = Math.min(bytes.length - filled, MAX_CHUNK_SIZE);
    const part = await files.readFile(path, start + filled, length).catch((thrown) => {
      throw fileError(thrown);
    });
    if (part.length === 0) throw new FirebaseError(CANNOT_SLICE_BLOB, "the file became shorter while it was read");
    bytes.set(part, filled);
    filled += part.length;
  }
  return bytes;
}

export async function writeLocalRange(
  files: NativeFiles,
  path: string,
  offset: number,
  bytes: Uint8Array,
): Promise<void> {
  let written = 0;
  do {
    const part = bytes.subarray(written, written + MAX_CHUNK_SIZE);
    await files.writeFile(localPath(path), offset + written, part).catch((thrown) => {
      throw fileError(thrown);
    });
    written += part.length;
  } while (written < bytes.length);
}

export async function writeLocalFile(path: string, bytes: Uint8Array): Promise<void> {
  await writeFile(localPath(path), bytes).catch((thrown) => {
    throw fileError(thrown);
  });
}

export async function moveLocalFile(files: NativeFiles | null, from: string, to: string): Promise<void> {
  const [source, target] = [localPath(from), localPath(to)];
  await (files ? files.renameFile(source, target) : rename(source, target)).catch((thrown) => {
    throw fileError(thrown);
  });
}

export async function discardLocalFile(files: NativeFiles | null, path: string): Promise<void> {
  const removed = files ? files.removeFile(localPath(path)) : unlink(localPath(path));
  await removed.catch(() => log("debug", "storage", "a partial download could not be deleted"));
}
