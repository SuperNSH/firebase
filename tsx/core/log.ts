import { redact } from "./redact";

export type LogLevel = "debug" | "verbose" | "info" | "warn" | "error" | "silent";

export interface LogEntry {
  level: LogLevel;
  message: string;
  type: string;
}

const ORDER: LogLevel[] = ["debug", "verbose", "info", "warn", "error", "silent"];

let threshold: LogLevel = "warn";
let sink: { callback: (entry: LogEntry) => void; level: LogLevel } | null = null;

const reaches = (level: LogLevel, limit: LogLevel) => ORDER.indexOf(level) >= ORDER.indexOf(limit);

export function setLogLevel(level: LogLevel): void {
  threshold = level;
}

export function onLog(callback: ((entry: LogEntry) => void) | null, options?: { level?: LogLevel }): void {
  sink = callback ? { callback, level: options?.level ?? "debug" } : null;
}

export function log(level: Exclude<LogLevel, "silent">, type: string, message: string): void {
  const safe = redact(message);
  if (sink && reaches(level, sink.level)) {
    try {
      sink.callback({ level, message: safe, type });
    } catch {
      console.error(`[${type}] the log callback failed`);
    }
  }
  if (!reaches(level, threshold)) return;
  const line = `[${type}] ${safe}`;
  if (level === "error") console.error(line);
  else if (level === "warn") console.warn(line);
  else console.log(line);
}
