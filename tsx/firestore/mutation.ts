import { splitServerPath, valueAt, type LiveDoc } from "./matcher";
import { compareValues, isNumber, listOf, numberOf, valuesEqual } from "./order";
import { isObject, pathFromName, type WireObject } from "./wire";

const NULL = { nullValue: null };

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function writePath(write: WireObject): string {
  const name = isObject(write.update) ? write.update.name : write.delete;
  return pathFromName(name).join("/");
}

function setAt(fields: WireObject, segments: readonly string[], value: WireObject): void {
  const [head, ...rest] = segments;
  if (head === undefined) return;
  if (rest.length === 0) {
    fields[head] = value;
    return;
  }
  const existing = fields[head];
  const inner = isObject(existing) && isObject(existing.mapValue) ? existing.mapValue : { fields: {} };
  if (!isObject(inner.fields)) inner.fields = {};
  fields[head] = { mapValue: inner };
  setAt(inner.fields as WireObject, rest, value);
}

function deleteAt(fields: WireObject, segments: readonly string[]): void {
  const [head, ...rest] = segments;
  if (head === undefined || !Object.hasOwn(fields, head)) return;
  if (rest.length === 0) {
    delete fields[head];
    return;
  }
  const existing = fields[head];
  if (isObject(existing) && isObject(existing.mapValue) && isObject(existing.mapValue.fields)) {
    deleteAt(existing.mapValue.fields, rest);
  }
}

function sum(base: WireObject, operand: WireObject): WireObject {
  if ("integerValue" in base && "integerValue" in operand) {
    return { integerValue: String(numberOf(base) + numberOf(operand)) };
  }
  return { doubleValue: numberOf(base) + numberOf(operand) };
}

function transformed(transform: WireObject, base: WireObject | undefined): WireObject {
  const operand = (name: string) => (isObject(transform[name]) ? (transform[name] as WireObject) : NULL);
  const elements = (name: string) => {
    const target = operand(name);
    const values = "values" in target ? target.values : undefined;
    return Array.isArray(values) ? values.filter(isObject) : [];
  };
  if ("setToServerValue" in transform) return NULL;
  if ("increment" in transform) return isNumber(base) ? sum(base, operand("increment")) : operand("increment");
  if ("maximum" in transform) {
    const value = operand("maximum");
    return isNumber(base) && compareValues(base, value) >= 0 ? base : value;
  }
  if ("minimum" in transform) {
    const value = operand("minimum");
    return isNumber(base) && compareValues(base, value) <= 0 ? base : value;
  }
  const existing = listOf(base) ?? [];
  if ("appendMissingElements" in transform) {
    const values = [...existing];
    for (const element of elements("appendMissingElements")) {
      if (!values.some((known) => valuesEqual(known, element))) values.push(element);
    }
    return { arrayValue: { values } };
  }
  if ("removeAllFromArray" in transform) {
    const removed = elements("removeAllFromArray");
    return { arrayValue: { values: existing.filter((known) => !removed.some((gone) => valuesEqual(gone, known))) } };
  }
  return base ?? NULL;
}

export function applyWrite(doc: LiveDoc | null, write: WireObject, path: string): LiveDoc | null {
  if (!isObject(write.update)) return null;
  const precondition = isObject(write.currentDocument) ? write.currentDocument : {};
  if (precondition.exists === true && doc === null) return null;
  if (precondition.exists === false && doc !== null) return doc;
  const update = isObject(write.update.fields) ? write.update.fields : {};
  let fields: WireObject;
  if (isObject(write.updateMask) && Array.isArray(write.updateMask.fieldPaths)) {
    fields = clone(doc?.fields ?? {});
    for (const fieldPath of write.updateMask.fieldPaths) {
      const segments = splitServerPath(String(fieldPath));
      const value = valueAt(update, segments);
      if (value === undefined) deleteAt(fields, segments);
      else setAt(fields, segments, clone(value));
    }
  } else {
    fields = clone(update);
  }
  const transforms = Array.isArray(write.updateTransforms) ? write.updateTransforms.filter(isObject) : [];
  for (const transform of transforms) {
    const segments = splitServerPath(String(transform.fieldPath));
    const base = doc ? valueAt(doc.fields, segments) : undefined;
    setAt(fields, segments, clone(transformed(transform, base)));
  }
  return { path, fields, createTime: doc?.createTime ?? null, updateTime: doc?.updateTime ?? null };
}
