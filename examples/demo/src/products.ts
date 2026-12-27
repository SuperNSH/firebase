import type { Route } from "../nav";

export type ProductRoute = Exclude<Route["name"], "home">;

export interface ProductEntry {
  route: ProductRoute;
  title: string;
  detail: string;
}

export const PRODUCTS: ProductEntry[] = [
  { route: "auth", title: "Authentication", detail: "Email and anonymous sign-in, tokens, users" },
  { route: "database", title: "Realtime Database", detail: "Reads, writes and live listeners" },
  { route: "storage", title: "Cloud Storage", detail: "Uploads with progress, downloads, metadata" },
  { route: "firestore", title: "Cloud Firestore", detail: "Writes and reads documents" },
  { route: "functions", title: "Cloud Functions", detail: "Callable functions" },
  { route: "data-connect", title: "Data Connect", detail: "Queries against a connector" },
  { route: "ai", title: "AI Logic", detail: "Text generation" },
  { route: "remote-config", title: "Remote Config", detail: "Defaults, fetch and activate" },
  { route: "installations", title: "Installations", detail: "Installation ids" },
  { route: "messaging", title: "Cloud Messaging", detail: "Tokens, topics, received messages" },
  { route: "analytics", title: "Analytics", detail: "Events, screen views, user properties" },
  { route: "monitor", title: "Performance", detail: "Traces and per-call network timings" },
];

const BY_ROUTE = new Map(PRODUCTS.map((entry) => [entry.route, entry]));

export function productEntry(route: ProductRoute): ProductEntry {
  const entry = BY_ROUTE.get(route);
  if (!entry) throw new Error(`no product entry for ${route}`);
  return entry;
}
