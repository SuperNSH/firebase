const ANSWERED = ["answered"];
const UNAVAILABLE = ["core/unavailable"];

export const rust: Record<string, string[]> = {
  ai: UNAVAILABLE,
  analytics: ANSWERED,
  "app-check": ANSWERED,
  "app-check.attest": ["app-check/needs-attestation"],
  "app-check.native": UNAVAILABLE,
  "app-distribution": UNAVAILABLE,
  auth: ANSWERED,
  crashlytics: [...UNAVAILABLE, "crashlytics/unavailable"],
  "data-connect": UNAVAILABLE,
  database: ANSWERED,
  "database.listen": ANSWERED,
  firestore: ANSWERED,
  functions: ANSWERED,
  "in-app-messaging": UNAVAILABLE,
  installations: ANSWERED,
  messaging: UNAVAILABLE,
  "native.late": ANSWERED,
  perf: ANSWERED,
  "phone-number-verification": UNAVAILABLE,
  "remote-config": ANSWERED,
  storage: ANSWERED,
};

export const tsx: Record<string, string[]> = {
  ...rust,
  "messaging.on": [...UNAVAILABLE, "answered"],
  monitor: ANSWERED,
  vertexai: UNAVAILABLE,
};

export function misses(expected: Record<string, string[]>, outcomes: Map<string, string>): string[] {
  const names = new Set([...Object.keys(expected), ...outcomes.keys()]);
  return [...names].flatMap((name) => {
    const outcome = outcomes.get(name) ?? "missing";
    const allowed = expected[name] ?? [];
    return allowed.includes(outcome) ? [] : [`${name}: ${outcome}, expected ${allowed.join(" or ") || "no such probe"}`];
  });
}
