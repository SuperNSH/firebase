const SECOND = 1_000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export function refreshDelay(remainingMs: number): number {
  const half = remainingMs / 2;
  const early = remainingMs <= 10 * MINUTE ? half : Math.min(half + 5 * MINUTE, remainingMs - 5 * MINUTE);
  return Math.min(Math.max(early, 30 * SECOND), DAY);
}

export function retryDelay(failures: number): number {
  return Math.min(30 * SECOND * 2 ** (failures - 1), 16 * MINUTE);
}

export function throttleDelay(status: number, failures: number): number {
  if (status === 403 || status === 404) return DAY;
  return Math.min(SECOND * 2 ** (failures - 1), 4 * HOUR);
}
