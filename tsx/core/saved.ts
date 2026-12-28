import { Storage } from "nsh";

export const SHARED_CACHE_BYTES = 3 * 1024 * 1024;

const CACHES = ["nsh.firebase.firestore.", "nsh.firebase.database.", "nsh.firebase.data-connect."];

export function utf8Length(text: string): number {
  let bytes = 0;
  for (let index = 0; index < text.length; index++) {
    const unit = text.charCodeAt(index);
    if (unit < 0x80) bytes += 1;
    else if (unit < 0x800) bytes += 2;
    else if (unit >= 0xd800 && unit <= 0xdbff && (text.charCodeAt(index + 1) & 0xfc00) === 0xdc00) {
      bytes += 4;
      index++;
    } else bytes += 3;
  }
  return bytes;
}

export function newestThatFit(lengths: readonly number[], room: number): number {
  let used = 0;
  for (let index = lengths.length - 1; index >= 0; index--) {
    used += lengths[index] + 1;
    if (used > room) return index + 1;
  }
  return 0;
}

export async function cacheRoom(key: string, limit: number): Promise<number> {
  let others = 0;
  for (const known of await Storage.keys()) {
    if (known === key || !CACHES.some((prefix) => known.startsWith(prefix))) continue;
    others += utf8Length((await Storage.getItem(known)) ?? "");
  }
  return Math.min(limit, Math.max(0, SHARED_CACHE_BYTES - others));
}

function holdsWrites(text: string | null): boolean {
  try {
    const saved = JSON.parse(text ?? "null") as { writes?: unknown } | null;
    return Array.isArray(saved?.writes) && saved.writes.length > 0;
  } catch {
    return false;
  }
}

export async function removeSavedExcept(prefix: string, kept: string): Promise<void> {
  for (const key of await Storage.keys()) {
    if (key.startsWith(prefix) && key !== kept) await Storage.removeItem(key);
  }
}

export async function removeSavedWithoutWrites(prefix: string, kept: string): Promise<void> {
  for (const key of await Storage.keys()) {
    if (!key.startsWith(prefix) || key === kept) continue;
    if (!holdsWrites(await Storage.getItem(key))) await Storage.removeItem(key);
  }
}

export function tokenSubject(token: string | null): string {
  try {
    const payload = token?.split(".")[1].replace(/-/g, "+").replace(/_/g, "/");
    const { sub } = JSON.parse(atob(payload ?? "")) as { sub?: unknown };
    return typeof sub === "string" ? sub : "";
  } catch {
    return "";
  }
}
