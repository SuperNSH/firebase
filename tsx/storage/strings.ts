import { FirebaseError } from "../core/error";
import { INVALID_ARGUMENT } from "./wire";

export const StringFormat = {
  RAW: "raw",
  BASE64: "base64",
  BASE64URL: "base64url",
  DATA_URL: "data_url",
} as const;

export type StringFormat = (typeof StringFormat)[keyof typeof StringFormat];

export interface StringData {
  bytes: Uint8Array;
  contentType: string | null;
}

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

function invalid(format: string): FirebaseError {
  return new FirebaseError(INVALID_ARGUMENT, `the string is not valid ${format}`);
}

function base64Bytes(text: string, format: "base64" | "base64url"): Uint8Array {
  const alphabet = LETTERS + (format === "base64url" ? "-_" : "+/");
  const body = text.replace(/=+$/, "");
  if (body.length % 4 === 1) throw invalid(format);
  const bytes = new Uint8Array(Math.floor((body.length * 6) / 8));
  let length = 0;
  let bits = 0;
  let value = 0;
  for (const letter of body) {
    const index = alphabet.indexOf(letter);
    if (index < 0) throw invalid(format);
    value = ((value << 6) | index) & 0xffff;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes[length++] = (value >> bits) & 0xff;
    }
  }
  return bytes;
}

function dataUrl(text: string): StringData {
  const comma = text.indexOf(",");
  if (!text.startsWith("data:") || comma < 0) throw invalid("data_url");
  const header = text.slice("data:".length, comma);
  const body = text.slice(comma + 1);
  const encoded = header.endsWith(";base64");
  const contentType = encoded ? header.slice(0, -";base64".length) : header;
  if (encoded) return { bytes: base64Bytes(body, "base64"), contentType: contentType || null };
  try {
    return { bytes: new TextEncoder().encode(decodeURIComponent(body)), contentType: contentType || null };
  } catch {
    throw invalid("data_url");
  }
}

export function stringData(text: string, format: StringFormat): StringData {
  switch (format) {
    case "raw":
      return { bytes: new TextEncoder().encode(text), contentType: null };
    case "base64":
    case "base64url":
      return { bytes: base64Bytes(text, format), contentType: null };
    case "data_url":
      return dataUrl(text);
    default:
      throw new FirebaseError(INVALID_ARGUMENT, "the string format is not raw, base64, base64url or data_url");
  }
}
