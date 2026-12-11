import { FunctionsError } from "./error";

const INT64 = "type.googleapis.com/google.protobuf.Int64Value";
const UINT64 = "type.googleapis.com/google.protobuf.UInt64Value";
const INT64_MIN = -(2n ** 63n);
const UINT64_MAX = 2n ** 64n - 1n;

function unsupported(what: string): FunctionsError {
  return new FunctionsError("functions/unsupported-type", `${what} cannot be sent to a function`);
}

function encodeInteger(value: bigint): unknown {
  if (value < INT64_MIN || value > UINT64_MAX) throw unsupported("an integer wider than 64 bits");
  return { "@type": value < 2n ** 63n ? INT64 : UINT64, value: value.toString() };
}

export function encode(value: unknown): unknown {
  if (value === null || value === undefined) return null;
  switch (typeof value) {
    case "boolean":
    case "string":
      return value;
    case "number":
      if (!Number.isFinite(value)) throw unsupported("a number that is not finite");
      return value;
    case "bigint":
      return encodeInteger(value);
    case "object":
      break;
    default:
      throw unsupported(`a ${typeof value}`);
  }
  if (value instanceof Date) {
    if (Number.isNaN(value.getTime())) throw unsupported("an invalid date");
    return value.toISOString();
  }
  if (Array.isArray(value)) return value.map(encode);
  if (ArrayBuffer.isView(value) && !(value instanceof DataView)) {
    return Array.from(value as unknown as ArrayLike<number | bigint>, encode);
  }
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, encode(item)]));
}

function decodeInteger(value: unknown): number | bigint {
  const text = typeof value === "number" ? String(value) : value;
  if (typeof text !== "string" || !/^-?\d+$/.test(text)) {
    throw new FunctionsError("functions/failed-to-parse-wrapped-number", "the function sent an integer that cannot be read");
  }
  const integer = Number(text);
  return Number.isSafeInteger(integer) ? integer : BigInt(text);
}

export function decode(value: unknown): unknown {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(decode);
  const record = value as Record<string, unknown>;
  if (record["@type"] === INT64 || record["@type"] === UINT64) return decodeInteger(record.value);
  return Object.fromEntries(Object.entries(record).map(([key, item]) => [key, decode(item)]));
}
