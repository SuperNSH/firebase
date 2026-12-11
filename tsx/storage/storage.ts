import { type FirebaseApp, getApp } from "../core/app";
import { FirebaseError } from "../core/error";
import { DownloadTask, objectStream } from "./download";
import { readLocalFile } from "./files";
import { bucketName, childPath, cleanPath, lastComponent, locationOf, parentPath } from "./paths";
import { type StringFormat, stringData } from "./strings";
import { jsonOf, type StorageRequest, type StorageResponse, StorageTransport, type TokenProvider } from "./transport";
import { bytesSource, type UploadJob, UploadTask } from "./upload";
import {
  downloadUrlFromMetadata,
  INVALID_ARGUMENT,
  type ListResult,
  NO_DEFAULT_BUCKET,
  NO_DOWNLOAD_TOKEN,
  type ObjectMetadata,
  objectsBase,
  objectUrl,
  parseListResult,
  parseObjectMetadata,
  type SettableMetadata,
  settableResource,
} from "./wire";

export type { TokenProvider } from "./transport";

export interface StorageWire {
  objectsBase: string;
  originUrl: string;
  authHeader(): Record<string, string>;
}

export interface ListOptions {
  maxResults?: number | null;
  pageToken?: string | null;
}

export interface StorageListResult {
  prefixes: StorageRef[];
  items: StorageRef[];
  nextPageToken?: string;
}

export interface EmulatorMockTokenOptions {
  mockUserToken?: string | null;
}

const RANGE_NOT_SATISFIABLE = 416;
const MAX_LIST_RESULTS = 1000;

function assertRetryTime(milliseconds: number): void {
  if (!(milliseconds >= 0)) {
    throw new FirebaseError(INVALID_ARGUMENT, "a retry time is a number of milliseconds, 0 or more");
  }
}

function assertSize(size: number | undefined): void {
  if (size !== undefined && !(Number.isInteger(size) && size >= 0)) {
    throw new FirebaseError(INVALID_ARGUMENT, "the largest size to download is a whole number of bytes, 0 or more");
  }
}

export class FirebaseStorage implements StorageWire {
  readonly app: FirebaseApp;
  readonly bucket: string;
  readonly transport: StorageTransport;

  constructor(app: FirebaseApp, bucketUrl?: string, transport: StorageTransport = new StorageTransport(app)) {
    const bucket = bucketUrl ?? app.options.storageBucket;
    if (!bucket) {
      throw new FirebaseError(NO_DEFAULT_BUCKET, "FirebaseOptions.storageBucket is empty");
    }
    this.app = app;
    this.bucket = bucketName(bucket);
    this.transport = transport;
  }

  get originUrl(): string {
    return this.app.serviceUrl("storage");
  }

  get objectsBase(): string {
    return objectsBase(this.originUrl, this.bucket);
  }

  get maxUploadRetryTime(): number {
    return this.transport.retryTimes.upload;
  }

  get maxDownloadRetryTime(): number {
    return this.transport.retryTimes.download;
  }

  get maxOperationRetryTime(): number {
    return this.transport.retryTimes.operation;
  }

  setMaxUploadRetryTime(milliseconds: number): void {
    assertRetryTime(milliseconds);
    this.transport.retryTimes.upload = milliseconds;
  }

  setMaxDownloadRetryTime(milliseconds: number): void {
    assertRetryTime(milliseconds);
    this.transport.retryTimes.download = milliseconds;
  }

  setMaxOperationRetryTime(milliseconds: number): void {
    assertRetryTime(milliseconds);
    this.transport.retryTimes.operation = milliseconds;
  }

  connectEmulator(host: string, port: number, options: EmulatorMockTokenOptions = {}): void {
    if (!host || !(port > 0)) {
      throw new FirebaseError(INVALID_ARGUMENT, "the emulator needs a host and a port");
    }
    this.app.connectEmulator("storage", { host, port });
    const token = options.mockUserToken;
    if (token) this.withAuth(() => token);
  }

  withAuth(auth: TokenProvider): FirebaseStorage {
    this.transport.auth = auth;
    return this;
  }

  authHeader(): Record<string, string> {
    return this.transport.authHeader();
  }

  ref(path = ""): StorageRef {
    return new StorageRef(this, path);
  }

  refFromURL(url: string): StorageRef {
    const { bucket, path } = locationOf(url, this.originUrl);
    const storage = bucket === this.bucket ? this : new FirebaseStorage(this.app, bucket, this.transport);
    return new StorageRef(storage, path);
  }
}

const instances = new WeakMap<FirebaseApp, Map<string, FirebaseStorage>>();

export function getStorage(app: FirebaseApp = getApp(), bucketUrl?: string): FirebaseStorage {
  const created = new FirebaseStorage(app, bucketUrl);
  const buckets = instances.get(app) ?? new Map<string, FirebaseStorage>();
  instances.set(app, buckets);
  const known = buckets.get(created.bucket);
  if (known) return known;
  buckets.set(created.bucket, created);
  return created;
}

export class StorageRef {
  readonly storage: FirebaseStorage;
  readonly path: string;

  constructor(storage: FirebaseStorage, path: string) {
    this.storage = storage;
    this.path = cleanPath(path);
  }

  get fullPath(): string {
    return this.path;
  }

  get name(): string {
    return lastComponent(this.path);
  }

  get bucket(): string {
    return this.storage.bucket;
  }

  get root(): StorageRef {
    return new StorageRef(this.storage, "");
  }

  get parent(): StorageRef | null {
    const path = parentPath(this.path);
    return path === null ? null : new StorageRef(this.storage, path);
  }

  child(path: string): StorageRef {
    return new StorageRef(this.storage, childPath(this.path, path));
  }

  toString(): string {
    return `gs://${this.bucket}/${this.path}`;
  }

  assertObject(): void {
    if (this.path === "") {
      throw new FirebaseError(INVALID_ARGUMENT, "the root of a bucket is not an object");
    }
  }

  upload(data: Uint8Array | ArrayBuffer | Blob, metadata?: SettableMetadata): UploadTask {
    return new UploadTask(this, { ...jobOf(data), metadata });
  }

  resumeUpload(data: Uint8Array | ArrayBuffer | Blob, sessionUrl: string): UploadTask {
    return new UploadTask(this, { ...jobOf(data), sessionUrl });
  }

  put(data: Uint8Array | ArrayBuffer | Blob, metadata?: SettableMetadata): UploadTask {
    return this.upload(data, metadata);
  }

  putBlob(blob: Blob, metadata?: SettableMetadata): UploadTask {
    return this.upload(blob, metadata);
  }

  putString(text: string, format: StringFormat = "raw", metadata?: SettableMetadata): UploadTask {
    const { bytes, contentType } = stringData(text, format);
    const open = async () => bytesSource(bytes, contentType);
    return new UploadTask(this, { open, size: bytes.length, metadata });
  }

  putFile(path: string, metadata?: SettableMetadata): UploadTask {
    const open = async () => {
      const file = await readLocalFile(path);
      return bytesSource(file.bytes, file.contentType);
    };
    return new UploadTask(this, { open, size: 0, metadata });
  }

  writeToFile(path: string): DownloadTask {
    return new DownloadTask(this, path);
  }

  async download(): Promise<Uint8Array> {
    return (await this.media()).bytes;
  }

  async getBytes(maxSize?: number): Promise<Uint8Array> {
    assertSize(maxSize);
    if (maxSize === undefined) return this.download();
    const response = await this.media({
      headers: { Range: `bytes=0-${Math.max(maxSize - 1, 0)}` },
      acceptStatus: RANGE_NOT_SATISFIABLE,
    });
    return response.status === RANGE_NOT_SATISFIABLE ? new Uint8Array(0) : response.bytes.slice(0, maxSize);
  }

  async getBlob(maxSize?: number): Promise<Blob> {
    const bytes = await this.getBytes(maxSize);
    return new Blob([bytes]);
  }

  getStream(maxSize?: number): ReadableStream<Uint8Array> {
    assertSize(maxSize);
    return objectStream(this, maxSize);
  }

  async downloadUrl(): Promise<string> {
    const metadata = await this.getMetadata();
    const url = downloadUrlFromMetadata(metadata, this.storage.originUrl);
    if (!url) {
      throw new FirebaseError(NO_DOWNLOAD_TOKEN, `${this.path} has no download token`);
    }
    return url;
  }

  async getMetadata(options: { signal?: AbortSignal } = {}): Promise<ObjectMetadata> {
    return parseObjectMetadata(jsonOf(await this.request({ kind: "operation", ...options })));
  }

  async updateMetadata(change: SettableMetadata): Promise<ObjectMetadata> {
    if (change.md5Hash !== undefined) {
      throw new FirebaseError(INVALID_ARGUMENT, "md5Hash can only be set by an upload");
    }
    const response = await this.request({
      kind: "operation",
      method: "PATCH",
      headers: { "Content-Type": "application/json; charset=utf-8" },
      body: JSON.stringify(settableResource(change)),
    });
    return parseObjectMetadata(jsonOf(response));
  }

  async list(maxResults?: number, pageToken?: string): Promise<ListResult> {
    if (maxResults !== undefined && !(Number.isInteger(maxResults) && maxResults >= 1 && maxResults <= MAX_LIST_RESULTS)) {
      throw new FirebaseError(INVALID_ARGUMENT, `maxResults is a whole number from 1 to ${MAX_LIST_RESULTS}`);
    }
    const prefix = this.path ? `${this.path}/` : "";
    let url = `${this.storage.objectsBase}?prefix=${encodeURIComponent(prefix)}&delimiter=/`;
    if (pageToken !== undefined) {
      url += `&pageToken=${encodeURIComponent(pageToken)}`;
    }
    if (maxResults !== undefined) {
      url += `&maxResults=${maxResults}`;
    }
    const response = await this.storage.transport.request({ kind: "operation", url, path: this.path });
    return parseListResult(jsonOf(response));
  }

  async listPage(options: ListOptions = {}): Promise<StorageListResult> {
    const page = await this.list(options.maxResults ?? undefined, options.pageToken ?? undefined);
    return {
      prefixes: page.prefixes.map((path) => new StorageRef(this.storage, path)),
      items: page.items.map((path) => new StorageRef(this.storage, path)),
      ...(page.nextPageToken === null ? {} : { nextPageToken: page.nextPageToken }),
    };
  }

  async listAll(): Promise<StorageListResult> {
    const all: StorageListResult = { prefixes: [], items: [] };
    let pageToken: string | undefined;
    do {
      const page = await this.listPage({ maxResults: MAX_LIST_RESULTS, pageToken });
      all.prefixes.push(...page.prefixes);
      all.items.push(...page.items);
      pageToken = page.nextPageToken;
    } while (pageToken !== undefined);
    return all;
  }

  async delete(): Promise<void> {
    await this.request({ kind: "operation", method: "DELETE" });
  }

  media(options: Pick<StorageRequest, "signal" | "headers" | "acceptStatus"> = {}): Promise<StorageResponse> {
    return this.request({ kind: "download", query: "?alt=media", ...options });
  }

  private async request(request: Omit<StorageRequest, "url" | "path"> & { query?: string }): Promise<StorageResponse> {
    this.assertObject();
    const { query = "", ...rest } = request;
    const url = `${objectUrl(this.storage.objectsBase, this.path)}${query}`;
    return this.storage.transport.request({ ...rest, url, path: this.path });
  }
}

function jobOf(data: Uint8Array | ArrayBuffer | Blob): Pick<UploadJob, "open" | "size"> {
  if (data instanceof Blob) {
    const source = { size: data.size, contentType: data.type || null, slice: (start: number, end: number) => data.slice(start, end) };
    return { open: async () => source, size: data.size };
  }
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
  return { open: async () => bytesSource(bytes, null), size: bytes.length };
}
