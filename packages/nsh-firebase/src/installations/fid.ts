const TABLE = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

export const VALID_FID_PATTERN = /^[cdef][A-Za-z0-9_-]{21}$/;

export function generateFid(): string {
  const bytes = new Uint8Array(17);
  crypto.getRandomValues(bytes);
  bytes[0] = 0b01110000 + (bytes[0] % 0b00010000);
  return base64Url(bytes).slice(0, 22);
}

export function isValidFid(fid: string): boolean {
  return VALID_FID_PATTERN.test(fid);
}

function base64Url(bytes: Uint8Array): string {
  let out = "";
  for (let at = 0; at < bytes.length; at += 3) {
    const b = [bytes[at], bytes[at + 1] ?? 0, bytes[at + 2] ?? 0];
    const n = (b[0] << 16) | (b[1] << 8) | b[2];
    out += TABLE[(n >> 18) & 63];
    out += TABLE[(n >> 12) & 63];
    if (at + 1 < bytes.length) out += TABLE[(n >> 6) & 63];
    if (at + 2 < bytes.length) out += TABLE[n & 63];
  }
  return out;
}
