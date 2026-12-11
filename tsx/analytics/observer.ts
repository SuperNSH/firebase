import { log } from "../core/log";
import { toFirebaseError } from "../core/error";
import type { Analytics } from "./native";

export interface AnalyticsObserverOptions<R> {
  analytics: Analytics;
  nameExtractor?: (route: R) => string | null;
  routeFilter?: (route: R) => boolean;
  onError?: (error: unknown) => void;
}

function defaultName(route: unknown): string | null {
  if (typeof route === "string") return route === "" ? null : route;
  const name = (route as { name?: unknown } | null)?.name;
  return typeof name === "string" ? name : null;
}

export class FirebaseAnalyticsObserver<R = unknown> {
  private shown: { route: R } | null = null;

  constructor(private readonly options: AnalyticsObserverOptions<R>) {}

  readonly onChange = (change: { routes: readonly R[] }): void => {
    const { routes } = change;
    if (routes.length === 0) return;
    const route = routes[routes.length - 1];
    if (this.shown?.route === route) return;
    this.shown = { route };
    if (this.options.routeFilter?.(route) === false) return;
    const name = (this.options.nameExtractor ?? defaultName)(route);
    if (name === null) return;
    this.options.analytics.logScreenView(name).catch((error: unknown) => this.failed(error));
  };

  private failed(error: unknown): void {
    if (this.options.onError) this.options.onError(error);
    else log("warn", "analytics", `the screen view was not logged: ${toFirebaseError(error).code}`);
  }
}
