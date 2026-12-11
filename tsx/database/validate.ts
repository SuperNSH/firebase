import { FirebaseError } from "../core/error";
import { WIRE_CODES } from "../core/wire.gen";
import { type Path, startsWith } from "./node";
import type { Json } from "./query";

const MAX_DEPTH = 32;
const MAX_STRING_BYTES = 10 * 1024 * 1024;
const FORBIDDEN_IN_KEYS = /[.#$/[\]\x00-\x1f\x7f]/;

export function invalidArgument(message: string): FirebaseError {
  return new FirebaseError(WIRE_CODES.database.invalidArgument, message);
}

function isPlainKey(key: string): boolean {
  return key !== "" && !FORBIDDEN_IN_KEYS.test(key);
}

export function readable(path: Path): Path {
  const named = path[0] === ".info" ? path.slice(1) : path;
  if (!named.every(isPlainKey)) throw invalidArgument("a path cannot hold . # $ [ or ]");
  return path;
}

export function writable(path: Path): Path {
  if (path[0] === ".info") throw invalidArgument(".info is read-only");
  return readable(path);
}

export function validPriority(priority: unknown): Json {
  const valid =
    priority === null ||
    typeof priority === "string" ||
    (typeof priority === "number" && Number.isFinite(priority)) ||
    isServerValue(priority);
  if (!valid) throw invalidArgument("a priority is a string, a finite number, a server value or null");
  return priority as Json;
}

function isServerValue(value: unknown): boolean {
  return typeof value === "object" && value !== null && ".sv" in value;
}

export function validValue(value: unknown, depth = 0): Json {
  if (depth > MAX_DEPTH) throw invalidArgument(`a value is at most ${MAX_DEPTH} levels deep`);
  if (value === null || typeof value === "boolean") return value;
  if (typeof value === "number") {
    if (!Number.isFinite(value)) throw invalidArgument("a number must be finite");
    return value;
  }
  if (typeof value === "string") {
    if (new TextEncoder().encode(value).length > MAX_STRING_BYTES) throw invalidArgument("a string is at most 10 MB");
    return value;
  }
  if (typeof value !== "object") throw invalidArgument(`a value cannot be ${typeof value}`);
  if (Array.isArray(value)) return Array.from(value, (item) => validValue(item, depth + 1));
  const out: { [key: string]: Json } = {};
  for (const [key, child] of Object.entries(value)) {
    if (key === ".priority") out[key] = validPriority(child);
    else if (key === ".value" || isPlainKey(key)) out[key] = validValue(child, depth + 1);
    else if (key === ".sv") out[key] = child as Json;
    else throw invalidArgument("a key cannot be empty or hold . # $ / [ or ]");
  }
  return out;
}

export function validUpdate(values: unknown): { [key: string]: Json } {
  if (typeof values !== "object" || values === null || Array.isArray(values)) {
    throw invalidArgument("an update is an object of paths and values");
  }
  const out: { [key: string]: Json } = {};
  const paths: Path[] = [];
  for (const [key, value] of Object.entries(values)) {
    const path = key.split("/").filter((part) => part !== "");
    const named = path[path.length - 1] === ".priority" ? path.slice(0, -1) : path;
    if (path.length === 0 || !named.every(isPlainKey)) throw invalidArgument("an update holds an invalid path");
    if (paths.some((other) => startsWith(path, other) || startsWith(other, path))) {
      throw invalidArgument("an update holds a path inside another of its paths");
    }
    paths.push(path);
    out[path.join("/")] = named === path ? validValue(value) : validPriority(value);
  }
  return out;
}
