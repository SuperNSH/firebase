import { FirebaseError } from "../core/error";
import { nativeFiles, type NativeFiles } from "../core/native";
import { discardLocalFile, MAX_WRITE_BYTES, moveLocalFile, writeLocalFile, writeLocalRange } from "./files";
import type { StorageRef } from "./storage";
import { StorageTask } from "./task";
import { CANCELED, CHUNK_SIZE, INVALID_ARGUMENT, MAX_CHUNK_SIZE, UNKNOWN, type ObjectMetadata } from "./wire";

export class RangeReader {
  private offset = 0;
  private chunkSize = CHUNK_SIZE;
  private metadata: ObjectMetadata | null = null;
  private etag: string | null = null;
  private readonly ref: StorageRef;
  private readonly limit: number;

  constructor(ref: StorageRef, limit = Infinity) {
    this.ref = ref;
    this.limit = limit;
  }

  async open(signal: AbortSignal): Promise<ObjectMetadata> {
    return (this.metadata ??= await this.ref.getMetadata({ signal }));
  }

  async next(signal: AbortSignal): Promise<Uint8Array | null> {
    const { size = 0, contentEncoding } = await this.open(signal);
    const total = Math.min(size, this.limit);
    if (this.offset >= total) return null;
    const end = Math.min(this.offset + this.chunkSize, total);
    const ranged = contentEncoding === undefined || contentEncoding === "identity";
    const headers = ranged ? { Range: `bytes=${this.offset}-${end - 1}` } : undefined;
    const response = await this.ref.media({ signal, headers });
    if (signal.aborted) throw new FirebaseError(CANCELED, "the download was stopped");
    const etag = response.headers.get("ETag");
    if (this.etag !== null && etag !== null && etag !== this.etag) {
      throw new FirebaseError(UNKNOWN, "the object changed while it was downloaded");
    }
    this.etag = etag;
    if (response.status !== 206) {
      const rest = response.bytes.slice(this.offset, Math.min(response.bytes.length, this.limit));
      this.offset = Infinity;
      return rest;
    }
    if (response.bytes.length === 0) {
      throw new FirebaseError(UNKNOWN, "the object ended before its size");
    }
    this.offset += response.bytes.length;
    this.chunkSize = Math.min(this.chunkSize * 2, MAX_CHUNK_SIZE);
    return response.bytes;
  }
}

export class DownloadTask extends StorageTask {
  private readonly path: string;
  private readonly reader: RangeReader;
  private readonly parts: Uint8Array[] = [];
  private written = 0;
  private files: NativeFiles | null = null;
  private partial = false;
  private moved = false;
  private work: Promise<unknown> = Promise.resolve();

  constructor(ref: StorageRef, path: string) {
    super(ref, 0);
    this.path = path;
    this.reader = new RangeReader(ref);
    this.start();
  }

  protected transfer(signal: AbortSignal): Promise<ObjectMetadata> {
    const download = this.work.then(() => this.download(signal));
    this.work = download.catch(() => {});
    return download;
  }

  protected canceled(): void {
    this.work = this.work.then(() => this.discard());
  }

  private async download(signal: AbortSignal): Promise<ObjectMetadata> {
    try {
      return await this.write(signal);
    } catch (thrown) {
      if (!signal.aborted) await this.discard();
      throw thrown;
    }
  }

  private get part(): string {
    return `${this.path}.part`;
  }

  private async discard(): Promise<void> {
    if (!this.partial) return;
    this.partial = false;
    await discardLocalFile(this.files, this.part);
  }

  private async write(signal: AbortSignal): Promise<ObjectMetadata> {
    this.ref.assertObject();
    const metadata = await this.reader.open(signal);
    if (signal.aborted || this.moved) return metadata;
    const size = metadata.size ?? 0;
    this.metadata = metadata;
    const files = nativeFiles();
    this.files = files;
    if (!files && size > MAX_WRITE_BYTES) {
      throw new FirebaseError(
        INVALID_ARGUMENT,
        `an object over ${MAX_WRITE_BYTES} bytes needs the native module to be written to a file`,
      );
    }
    this.report(this.received(), size);
    while (!signal.aborted) {
      const bytes = await this.reader.next(signal);
      if (bytes === null) break;
      if (files) {
        this.partial = true;
        await writeLocalRange(files, this.part, this.written, bytes);
        this.written += bytes.length;
      } else {
        this.parts.push(bytes);
      }
      if (!signal.aborted) this.report(this.received(), size);
    }
    if (signal.aborted) return metadata;
    if (!files) {
      this.partial = true;
      await writeLocalFile(this.part, joined(this.parts));
    } else if (this.written === 0) {
      this.partial = true;
      await writeLocalRange(files, this.part, 0, new Uint8Array(0));
    }
    if (signal.aborted) return metadata;
    await moveLocalFile(files, this.part, this.path);
    this.partial = false;
    this.moved = true;
    return metadata;
  }

  private received(): number {
    return this.parts.reduce((total, part) => total + part.length, this.written);
  }
}

function joined(parts: Uint8Array[]): Uint8Array {
  const bytes = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.length;
  }
  return bytes;
}

export function objectStream(ref: StorageRef, limit?: number): ReadableStream<Uint8Array> {
  const controller = new AbortController();
  const reader = new RangeReader(ref, limit);
  return new ReadableStream<Uint8Array>({
    async pull(stream) {
      const part = await reader.next(controller.signal);
      if (part === null) stream.close();
      else stream.enqueue(part);
    },
    cancel() {
      controller.abort();
    },
  });
}
