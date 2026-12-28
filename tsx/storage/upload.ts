import { FirebaseError } from "../core/error";
import { Backoff, isTransient, storageError } from "./retry";
import type { StorageRef } from "./storage";
import { StorageTask } from "./task";
import { jsonOf, type StorageResponse, type TokenProvider } from "./transport";
import {
  CANNOT_SLICE_BLOB,
  CHUNK_SIZE,
  INVALID_CHECKSUM,
  MAX_CHUNK_SIZE,
  RETRY_LIMIT_EXCEEDED,
  SERVER_FILE_WRONG_SIZE,
  parseObjectMetadata,
  settableResource,
  startUrl,
  type ObjectMetadata,
  type SettableMetadata,
} from "./wire";

export type { UploadProgress, UploadState } from "./task";

export type UploadAuth = TokenProvider;

export interface UploadSource {
  size: number;
  contentType: string | null;
  slice(start: number, end: number): Uint8Array | Blob | Promise<Uint8Array>;
  release?(): Promise<void>;
}

export interface UploadJob {
  open: () => Promise<UploadSource>;
  size: number;
  metadata?: SettableMetadata;
  sessionUrl?: string;
}

export function bytesSource(bytes: Uint8Array, contentType: string | null): UploadSource {
  return { size: bytes.length, contentType, slice: (start, end) => bytes.slice(start, end) };
}

export class UploadTask extends StorageTask {
  private readonly job: UploadJob;
  private source: UploadSource | null = null;
  private session: string | null;
  private chunkSize = CHUNK_SIZE;
  private backoff = new Backoff();
  private dropped = false;

  constructor(ref: StorageRef, job: UploadJob) {
    super(ref, job.size);
    this.job = job;
    this.session = job.sessionUrl ?? null;
    const given = job.metadata ? settableResource(job.metadata) : {};
    this.metadata = { ...this.metadata, ...parseObjectMetadata({ ...given, bucket: ref.bucket, name: ref.fullPath }) };
    this.start();
  }

  get sessionUrl(): string | null {
    return this.session;
  }

  protected async transfer(signal: AbortSignal): Promise<ObjectMetadata> {
    try {
      const metadata = await this.sendAll(signal);
      if (!signal.aborted) await this.release();
      return metadata;
    } catch (thrown) {
      if (!signal.aborted) await this.release();
      throw thrown;
    }
  }

  private async sendAll(signal: AbortSignal): Promise<ObjectMetadata> {
    this.ref.assertObject();
    const source = (this.source ??= await this.job.open());
    if (this.dropped) await this.release();
    if (signal.aborted) return this.metadata;
    this.report(this.snapshot.bytesTransferred, source.size);
    this.backoff = new Backoff();
    this.chunkSize = CHUNK_SIZE;
    for (;;) {
      try {
        return this.checked(await this.upload(source, signal));
      } catch (thrown) {
        const error = storageError(thrown);
        if (signal.aborted || !isTransient(error)) throw error;
        this.chunkSize = CHUNK_SIZE;
        await this.backoff.afterFailure(error, this.ref.storage.maxUploadRetryTime, signal);
      }
    }
  }

  private async release(): Promise<void> {
    await this.source?.release?.();
  }

  protected override canceled(): void {
    this.dropped = true;
    void this.release();
    if (this.session === null) return;
    this.send({ url: this.session, command: "cancel" }).catch(() => {});
  }

  private async upload(source: UploadSource, signal: AbortSignal): Promise<ObjectMetadata> {
    const session = (this.session ??= await this.startSession(source, signal));
    const query = await this.send({ url: session, command: "query", signal });
    const status = uploadStatus(query, ["active", "final"]);
    let offset = sizeReceived(query);
    if (offset > source.size || (status === "final" && offset !== source.size)) {
      throw new FirebaseError(
        SERVER_FILE_WRONG_SIZE,
        `the server holds ${offset} bytes of the ${source.size} to upload`,
      );
    }
    if (signal.aborted) return this.metadata;
    if (status === "final") return this.ref.getMetadata();
    this.report(offset, source.size);

    while (!signal.aborted) {
      const end = Math.min(offset + this.chunkSize, source.size);
      const last = end === source.size;
      const command = offset === end ? "finalize" : last ? "upload, finalize" : "upload";
      const response = await this.send({
        url: session,
        command,
        signal,
        headers: { "X-Goog-Upload-Offset": String(offset), "Content-Type": "application/octet-stream" },
        body: offset === end ? undefined : await slice(source, offset, end),
      });
      if (uploadStatus(response, last ? ["final"] : ["active", "final"]) === "final") {
        return parseObjectMetadata(jsonOf(response));
      }
      if (signal.aborted) break;
      offset = end;
      this.backoff.reset();
      this.chunkSize = Math.min(this.chunkSize * 2, MAX_CHUNK_SIZE);
      this.report(offset, source.size);
    }
    return this.metadata;
  }

  private async startSession(source: UploadSource, signal: AbortSignal): Promise<string> {
    const contentType = this.job.metadata?.contentType ?? source.contentType ?? "application/octet-stream";
    const resource = this.job.metadata ? settableResource(this.job.metadata) : {};
    const response = await this.send({
      url: startUrl(this.ref.storage.objectsBase, this.ref.fullPath),
      command: "start",
      signal,
      headers: {
        "X-Goog-Upload-Protocol": "resumable",
        "X-Goog-Upload-Header-Content-Length": String(source.size),
        "X-Goog-Upload-Header-Content-Type": contentType,
        "Content-Type": "application/json; charset=utf-8",
      },
      body: JSON.stringify({ ...resource, name: this.ref.fullPath, contentType }),
    });
    uploadStatus(response, ["active"]);
    const session = response.headers.get("X-Goog-Upload-URL");
    if (!session) {
      throw new FirebaseError(RETRY_LIMIT_EXCEEDED, "the start response has no X-Goog-Upload-URL");
    }
    return session;
  }

  private send(request: {
    url: string;
    command: string;
    signal?: AbortSignal;
    headers?: Record<string, string>;
    body?: string | Uint8Array | Blob;
  }): Promise<StorageResponse> {
    const { command, headers, ...rest } = request;
    return this.ref.storage.transport.attempt({
      ...rest,
      kind: "upload",
      path: this.ref.fullPath,
      method: "POST",
      headers: { "X-Goog-Upload-Command": command, ...headers },
    });
  }

  private checked(metadata: ObjectMetadata): ObjectMetadata {
    const expected = this.job.metadata?.md5Hash;
    if (expected && metadata.md5Hash && metadata.md5Hash !== expected) {
      throw new FirebaseError(INVALID_CHECKSUM, "the uploaded object has another MD5 hash than the one given");
    }
    return metadata;
  }
}

async function slice(source: UploadSource, start: number, end: number): Promise<Uint8Array | Blob> {
  try {
    return await source.slice(start, end);
  } catch {
    throw new FirebaseError(CANNOT_SLICE_BLOB, "the data to upload could not be read");
  }
}

function sizeReceived(query: StorageResponse): number {
  const size = query.headers.get("X-Goog-Upload-Size-Received");
  if (!size || !/^\d+$/.test(size)) {
    throw new FirebaseError(RETRY_LIMIT_EXCEEDED, "the query response has no X-Goog-Upload-Size-Received");
  }
  return Number(size);
}

function uploadStatus(response: StorageResponse, allowed: string[]): string {
  const status = response.headers.get("X-Goog-Upload-Status");
  if (!status || !allowed.includes(status)) {
    throw new FirebaseError(
      RETRY_LIMIT_EXCEEDED,
      `the upload status is ${status ?? "missing"}, not one of ${allowed.join("/")}`,
    );
  }
  return status;
}
