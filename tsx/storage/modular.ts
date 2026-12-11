import { FirebaseError } from "../core/error";
import type { DownloadTask } from "./download";
import { isUrl } from "./paths";
import {
  type EmulatorMockTokenOptions,
  FirebaseStorage,
  type ListOptions,
  type StorageListResult,
  type StorageRef,
} from "./storage";
import type { StringFormat } from "./strings";
import type { UploadTask } from "./upload";
import { INVALID_ARGUMENT, type ObjectMetadata, type SettableMetadata } from "./wire";

export interface UploadResult {
  metadata: ObjectMetadata;
  ref: StorageRef;
}

export function connectStorageEmulator(
  storage: FirebaseStorage,
  host: string,
  port: number,
  options?: EmulatorMockTokenOptions,
): void {
  storage.connectEmulator(host, port, options);
}

export function ref(storage: FirebaseStorage, urlOrPath?: string): StorageRef;
export function ref(reference: StorageRef, path?: string): StorageRef;
export function ref(storageOrRef: FirebaseStorage | StorageRef, path?: string): StorageRef {
  if (storageOrRef instanceof FirebaseStorage) {
    return path !== undefined && isUrl(path) ? storageOrRef.refFromURL(path) : storageOrRef.ref(path);
  }
  if (path === undefined) return storageOrRef;
  if (isUrl(path)) {
    throw new FirebaseError(INVALID_ARGUMENT, "a URL makes a reference from a storage instance only");
  }
  return storageOrRef.child(path);
}

export async function deleteObject(reference: StorageRef): Promise<void> {
  await reference.delete();
}

export async function getBlob(reference: StorageRef, maxDownloadSizeBytes?: number): Promise<Blob> {
  return reference.getBlob(maxDownloadSizeBytes);
}

export async function getBytes(reference: StorageRef, maxDownloadSizeBytes?: number): Promise<ArrayBuffer> {
  const bytes = await reference.getBytes(maxDownloadSizeBytes);
  return bytes.slice().buffer as ArrayBuffer;
}

export function getStream(reference: StorageRef, maxDownloadSizeBytes?: number): ReadableStream<Uint8Array> {
  return reference.getStream(maxDownloadSizeBytes);
}

export async function getDownloadURL(reference: StorageRef): Promise<string> {
  return reference.downloadUrl();
}

export async function getMetadata(reference: StorageRef): Promise<ObjectMetadata> {
  return reference.getMetadata();
}

export async function updateMetadata(reference: StorageRef, metadata: SettableMetadata): Promise<ObjectMetadata> {
  return reference.updateMetadata(metadata);
}

export async function list(reference: StorageRef, options?: ListOptions): Promise<StorageListResult> {
  return reference.listPage(options);
}

export async function listAll(reference: StorageRef): Promise<StorageListResult> {
  return reference.listAll();
}

export async function uploadBytes(
  reference: StorageRef,
  data: Uint8Array | ArrayBuffer | Blob,
  metadata?: SettableMetadata,
): Promise<UploadResult> {
  return { metadata: await reference.upload(data, metadata).result, ref: reference };
}

export function uploadBytesResumable(
  reference: StorageRef,
  data: Uint8Array | ArrayBuffer | Blob,
  metadata?: SettableMetadata,
): UploadTask {
  return reference.upload(data, metadata);
}

export function uploadString(
  reference: StorageRef,
  text: string,
  format?: StringFormat,
  metadata?: SettableMetadata,
): UploadTask {
  return reference.putString(text, format, metadata);
}

export function putFile(reference: StorageRef, filePath: string, metadata?: SettableMetadata): UploadTask {
  return reference.putFile(filePath, metadata);
}

export function writeToFile(reference: StorageRef, filePath: string): DownloadTask {
  return reference.writeToFile(filePath);
}

export async function setMaxUploadRetryTime(storage: FirebaseStorage, milliseconds: number): Promise<void> {
  storage.setMaxUploadRetryTime(milliseconds);
}

export async function setMaxDownloadRetryTime(storage: FirebaseStorage, milliseconds: number): Promise<void> {
  storage.setMaxDownloadRetryTime(milliseconds);
}

export async function setMaxOperationRetryTime(storage: FirebaseStorage, milliseconds: number): Promise<void> {
  storage.setMaxOperationRetryTime(milliseconds);
}
