import { ErrorBoundary, type JSX } from "nsh";
import { Crashlytics } from "./crashlytics";
import type { RecordErrorOptions } from "./report";

export interface CrashlyticsBoundaryProps {
  fallback: JSX.Element | ((error: unknown, reset: () => void) => JSX.Element);
  crashlytics?: Crashlytics;
  report?: RecordErrorOptions;
  children?: JSX.Element;
}

export function CrashlyticsBoundary(props: CrashlyticsBoundaryProps) {
  const crashlytics = props.crashlytics ?? new Crashlytics();
  return (
    <ErrorBoundary
      fallback={(error, reset) => {
        crashlytics.recordError(error, props.report).catch(() => {});
        return typeof props.fallback === "function" ? props.fallback(error, reset) : props.fallback;
      }}
    >
      {props.children}
    </ErrorBoundary>
  );
}
