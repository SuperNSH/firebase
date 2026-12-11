import { CODES, FirebaseError } from "../core";
import type { WireCalls, WireStackFrame } from "../core/wire.gen";

export type StackFrame = WireStackFrame;

export interface RecordErrorInput {
  code?: number | string;
  message: string;
  stack?: string;
  name?: string;
  frames?: StackFrame[];
}

export interface RecordErrorOptions {
  name?: string;
  fatal?: boolean;
  reason?: string;
  information?: readonly unknown[];
}

type Report = WireCalls["firebase.crashlytics.recordError"]["args"];

const V8_FRAME = /^\s*at (?:(.*?) \()?([^()]+?)(?::(\d+))?(?::(\d+))?\)?$/;
const JSC_FRAME = /^\s*([^@]*)@(.+?)(?::(\d+))?(?::(\d+))?$/;

function frameOf(line: string): StackFrame | null {
  const match = V8_FRAME.exec(line) ?? JSC_FRAME.exec(line);
  if (!match || match[3] === undefined) return null;
  const [, method, file, lineNumber, column] = match;
  return {
    file,
    line: Number(lineNumber),
    ...(column === undefined ? {} : { column: Number(column) }),
    method: method || "<anonymous>",
  };
}

export function framesOf(stack: string): StackFrame[] {
  return stack.split("\n").flatMap((line) => frameOf(line) ?? []);
}

function isCode(value: unknown): value is number | string {
  return typeof value === "string" || (typeof value === "number" && Number.isFinite(value));
}

function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

function thrownReport(error: Error): Report {
  const { code } = error as { code?: unknown };
  const frames = framesOf(error.stack ?? "");
  return {
    message: error.message,
    name: error.name,
    ...(isCode(code) ? { code } : {}),
    ...(error.stack ? { stack: error.stack } : {}),
    ...(frames.length > 0 ? { frames } : {}),
  };
}

function inputReport(input: Partial<RecordErrorInput>): Report {
  const { code, message, stack, name, frames = framesOf(String(stack ?? "")) } = input;
  if (typeof message !== "string" || (code !== undefined && !isCode(code))) {
    throw invalid("crashlytics.recordError needs a finite number or string code and a string message");
  }
  if (stack !== undefined && typeof stack !== "string") {
    throw invalid("crashlytics.recordError needs the stack as a string");
  }
  return {
    message,
    ...(code === undefined ? {} : { code }),
    ...(name === undefined ? {} : { name }),
    ...(stack === undefined ? {} : { stack }),
    ...(frames.length > 0 ? { frames } : {}),
  };
}

function baseReport(error: unknown): Report {
  if (error instanceof Error) return thrownReport(error);
  if (typeof error === "object" && error !== null) return inputReport(error);
  return { message: String(error) };
}

export function reportOf(error: unknown, options: RecordErrorOptions): Report {
  const { name, fatal, reason, information } = options;
  return {
    ...baseReport(error),
    ...(name === undefined ? {} : { name }),
    ...(fatal === undefined ? {} : { fatal }),
    ...(reason === undefined ? {} : { reason }),
    ...(information === undefined ? {} : { information: information.map(String) }),
  };
}
