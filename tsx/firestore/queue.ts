import { CODES, type FirebaseError } from "../core/error";
import {
  ABORTED,
  CANCELLED,
  DEADLINE_EXCEEDED,
  FAILED_PRECONDITION,
  INTERNAL,
  INVALID_ARGUMENT_CODE,
  isObject,
  RESOURCE_EXHAUSTED,
  UNAUTHENTICATED,
  UNAVAILABLE,
  UNKNOWN,
  type WireObject,
} from "./wire";

const TRANSIENT: string[] = [
  ABORTED,
  CANCELLED,
  DEADLINE_EXCEEDED,
  INTERNAL,
  RESOURCE_EXHAUSTED,
  UNAUTHENTICATED,
  UNAVAILABLE,
  UNKNOWN,
];

export function transient({ code }: FirebaseError): boolean {
  if (code.startsWith("firestore/")) return TRANSIENT.includes(code);
  return !code.startsWith("core/") || code === CODES.network || code === CODES.timeout;
}

export function offline({ code }: FirebaseError): boolean {
  return code === CODES.network || code === CODES.timeout || code === UNAVAILABLE;
}

export function transactionClosed({ code, message }: FirebaseError): boolean {
  const refused = code === INVALID_ARGUMENT_CODE || code === ABORTED || code === FAILED_PRECONDITION;
  return refused && message.toLowerCase().includes("transaction");
}

export function incrementTargets(writes: WireObject[]): string[] {
  return writes
    .filter(
      (write) =>
        Array.isArray(write.updateTransforms) &&
        write.updateTransforms.some((transform) => isObject(transform) && transform.increment !== undefined),
    )
    .flatMap((write) => (isObject(write.update) && typeof write.update.name === "string" ? [write.update.name] : []));
}

export function creates(writes: WireObject[]): boolean {
  return writes.some((write) => isObject(write.currentDocument) && write.currentDocument.exists === false);
}

export function applied(targets: string[], before: WireObject, now: WireObject): boolean {
  return !targets.some((name) => before[name] === now[name]);
}
