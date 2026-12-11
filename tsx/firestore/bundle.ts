import type { FirebaseError } from "../core/error";
import type { LocalCache, NamedQueryRecord } from "./cache";
import type { LiveDoc } from "./matcher";
import { compareTimes } from "./order";
import { Timestamp } from "./values";
import { invalidArgument, isObject, pathFromName, type WireObject } from "./wire";

export type TaskState = "Running" | "Success" | "Error";

export interface LoadBundleTaskProgress {
  documentsLoaded: number;
  totalDocuments: number;
  bytesLoaded: number;
  totalBytes: number;
  taskState: TaskState;
}

export interface BundleElement {
  json: WireObject;
  bytes: number;
}

export type BundleData = string | ArrayBuffer | Uint8Array | ReadableStream<Uint8Array>;

const DIGIT_0 = 0x30;
const DIGIT_9 = 0x39;
const WHITESPACE = new Set([0x09, 0x0a, 0x0d, 0x20]);

export function wireTime(value: unknown): string | null {
  if (typeof value === "string") return value;
  if (!isObject(value) || value.seconds === undefined) return null;
  return new Timestamp(Number(value.seconds), Number(value.nanos ?? 0)).toWire();
}

export function readBundle(bytes: Uint8Array): BundleElement[] {
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const elements: BundleElement[] = [];
  let offset = 0;
  while (offset < bytes.length) {
    while (offset < bytes.length && WHITESPACE.has(bytes[offset]!)) offset++;
    if (offset === bytes.length) break;
    let end = offset;
    while (end < bytes.length && bytes[end]! >= DIGIT_0 && bytes[end]! <= DIGIT_9) end++;
    if (end === offset) throw invalidArgument("a bundle element does not start with its length");
    const length = Number(decoder.decode(bytes.subarray(offset, end)));
    if (end + length > bytes.length) throw invalidArgument("the bundle ends inside an element");
    let json: unknown;
    try {
      json = JSON.parse(decoder.decode(bytes.subarray(end, end + length)));
    } catch {
      throw invalidArgument("a bundle element is not JSON");
    }
    if (!isObject(json)) throw invalidArgument("a bundle element is not an object");
    elements.push({ json, bytes: end + length - offset });
    offset = end + length;
  }
  return elements;
}

function bundledDoc(document: WireObject, path: string): LiveDoc {
  return {
    path,
    fields: isObject(document.fields) ? document.fields : {},
    createTime: wireTime(document.createTime),
    updateTime: wireTime(document.updateTime),
  };
}

function namedQueryOf(named: WireObject): NamedQueryRecord {
  const bundled = named.bundledQuery;
  if (typeof named.name !== "string" || !isObject(bundled) || typeof bundled.parent !== "string" || !isObject(bundled.structuredQuery)) {
    throw invalidArgument("a named query in the bundle has no name, parent or query");
  }
  return {
    name: named.name,
    parent: bundled.parent,
    query: bundled.structuredQuery,
    limitToLast: bundled.limitType === "LAST",
    readTime: wireTime(named.readTime),
  };
}

export function applyBundle(
  cache: LocalCache,
  bytes: Uint8Array,
  report: (progress: LoadBundleTaskProgress) => void,
): LoadBundleTaskProgress {
  const [first, ...rest] = readBundle(bytes);
  const metadata = first?.json.metadata;
  if (!isObject(metadata) || typeof metadata.id !== "string") throw invalidArgument("a bundle starts with its metadata");
  const totalDocuments = Number(metadata.totalDocuments ?? 0);
  const totalBytes = Number(metadata.totalBytes ?? bytes.length);
  const createTime = wireTime(metadata.createTime);
  const success: LoadBundleTaskProgress = {
    documentsLoaded: totalDocuments,
    totalDocuments,
    bytesLoaded: totalBytes,
    totalBytes,
    taskState: "Success",
  };
  const known = cache.bundle(metadata.id);
  if (known?.createTime && createTime && compareTimes(known.createTime, createTime) >= 0) {
    report(success);
    return success;
  }
  const progress: LoadBundleTaskProgress = { ...success, documentsLoaded: 0, bytesLoaded: 0, taskState: "Running" };
  report({ ...progress });
  const documents: [string, LiveDoc | null][] = [];
  const queries: NamedQueryRecord[] = [];
  let expecting: string | null = null;
  for (const { json, bytes: size } of rest) {
    progress.bytesLoaded += size;
    let loaded = false;
    if (isObject(json.metadata)) throw invalidArgument("the bundle has its metadata twice");
    if (expecting !== null && !isObject(json.document)) {
      throw invalidArgument("a bundled document is missing after its metadata");
    }
    if (isObject(json.namedQuery)) queries.push(namedQueryOf(json.namedQuery));
    if (isObject(json.documentMetadata)) {
      const path = pathFromName(json.documentMetadata.name).join("/");
      if (json.documentMetadata.exists === true) {
        expecting = path;
      } else {
        documents.push([path, null]);
        loaded = true;
      }
    }
    if (isObject(json.document)) {
      const path = pathFromName(json.document.name).join("/");
      if (expecting !== path) throw invalidArgument("a bundled document comes without its metadata");
      expecting = null;
      documents.push([path, bundledDoc(json.document, path)]);
      loaded = true;
    }
    if (loaded) {
      progress.documentsLoaded += 1;
      report({ ...progress });
    }
  }
  if (expecting !== null) throw invalidArgument("the bundle ends before a document its metadata announced");
  if (progress.documentsLoaded !== totalDocuments) {
    throw invalidArgument(`the bundle announced ${totalDocuments} documents and holds ${progress.documentsLoaded}`);
  }
  for (const [path, doc] of documents) cache.remember(path, doc);
  for (const query of queries) cache.saveNamedQuery(query);
  cache.saveBundle({ id: metadata.id, createTime });
  report(success);
  return success;
}

export async function bundleBytes(data: BundleData): Promise<Uint8Array> {
  if (typeof data === "string") return new TextEncoder().encode(data);
  if (data instanceof Uint8Array) return data;
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  const reader = data.getReader();
  const chunks: Uint8Array[] = [];
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
  }
  const whole = new Uint8Array(chunks.reduce((total, chunk) => total + chunk.length, 0));
  let offset = 0;
  for (const chunk of chunks) {
    whole.set(chunk, offset);
    offset += chunk.length;
  }
  return whole;
}

interface ProgressObserver {
  next?: (progress: LoadBundleTaskProgress) => unknown;
  error?: (error: FirebaseError) => unknown;
  complete?: () => void;
}

export class LoadBundleTask implements PromiseLike<LoadBundleTaskProgress> {
  private readonly observers: ProgressObserver[] = [];
  private readonly finished: Promise<LoadBundleTaskProgress>;
  private last: LoadBundleTaskProgress | null = null;

  constructor(run: (report: (progress: LoadBundleTaskProgress) => void) => Promise<LoadBundleTaskProgress>) {
    this.finished = Promise.resolve()
      .then(() => run((progress) => this.report(progress)))
      .then(
        (progress) => {
          for (const observer of this.observers) observer.complete?.();
          return progress;
        },
        (error: FirebaseError) => {
          const state = this.last ?? { documentsLoaded: 0, totalDocuments: 0, bytesLoaded: 0, totalBytes: 0 };
          this.report({ ...state, taskState: "Error" });
          for (const observer of this.observers) observer.error?.(error);
          throw error;
        },
      );
    this.finished.catch(() => undefined);
  }

  onProgress(
    next?: (progress: LoadBundleTaskProgress) => unknown,
    error?: (error: FirebaseError) => unknown,
    complete?: () => void,
  ): void {
    this.observers.push({ next, error, complete });
  }

  then<T = LoadBundleTaskProgress, R = never>(
    onFulfilled?: ((progress: LoadBundleTaskProgress) => T | PromiseLike<T>) | null,
    onRejected?: ((error: FirebaseError) => R | PromiseLike<R>) | null,
  ): Promise<T | R> {
    return this.finished.then(onFulfilled, onRejected);
  }

  catch<R = never>(onRejected: (error: FirebaseError) => R | PromiseLike<R>): Promise<LoadBundleTaskProgress | R> {
    return this.finished.catch(onRejected);
  }

  private report(progress: LoadBundleTaskProgress): void {
    this.last = progress;
    for (const observer of this.observers) observer.next?.({ ...progress });
  }
}
