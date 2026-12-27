const FIREBASE_HOST = /^([^.]+)\.(?:.+\.)?(?:firebaseio\.com|firebasedatabase\.app)$/i;

export interface Endpoint {
  base: string;
  secure: boolean;
  host: string;
  namespace: string | null;
}

export function parseEndpoint(url: string): Endpoint {
  const [address, query = ""] = url.split("?");
  const base = address.replace(/\/+$/, "");
  const host = base.replace(/^[a-z]+:\/\//i, "").split("/")[0];
  const named = query.split("&").find((pair) => pair.startsWith("ns="));
  const namespace = named ? decodeURIComponent(named.slice("ns=".length)) : (FIREBASE_HOST.exec(host)?.[1] ?? null);
  return { base, secure: !base.startsWith("http://"), host, namespace };
}

export function isFirebaseHost(host: string): boolean {
  return FIREBASE_HOST.test(host);
}

function namespaceParams(namespace: string | null, host: string): string[] {
  if (namespace === null || host.toLowerCase().startsWith(`${namespace.toLowerCase()}.`)) return [];
  return [`ns=${encodeURIComponent(namespace)}`];
}

export function socketUrl({ secure, namespace }: Endpoint, host: string): string {
  const params = ["v=5", ...namespaceParams(namespace, host)];
  return `${secure ? "wss" : "ws"}://${host}/.ws?${params.join("&")}`;
}

export function longPollUrl({ secure, namespace }: Endpoint, host: string): string {
  const params = ["v=5", ...namespaceParams(namespace, host)];
  return `${secure ? "https" : "http"}://${host}/.lp?${params.join("&")}`;
}

export function restUrl({ base, host, namespace }: Endpoint, path: string, params: [string, string][]): string {
  const pairs = [...params.map(([name, value]) => `${name}=${value}`), ...namespaceParams(namespace, host)];
  const query = pairs.length === 0 ? "" : `?${pairs.join("&")}`;
  return `${base}/${path}.json${query}`;
}
