import { host, mount, signal, Text, UrlScheme, View } from "nsh";

const CALLBACK_PATH = "/__/nsh-firebase/callback";
const OPTIONS = {
  apiKey: "demo-nsh-fake-api-key",
  appId: "1:000000000000:web:demo-nsh",
  projectId: "demo-nsh",
  measurementId: "G-DEMONSH000",
};

const lines = signal<string[]>([]);
const outcomes: Record<string, string> = {};

function codeOf(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error);
  return /"code":"([a-z-]+\/[a-z-]+)"/.exec(message)?.[1] ?? message;
}

function record(name: string, outcome: string): void {
  outcomes[name] = outcome;
  lines.update((shown) => [...shown, `${name} ${outcome}`]);
}

async function probe(name: string, work: () => Promise<unknown>): Promise<unknown> {
  try {
    const reply = await work();
    record(name, `ok ${JSON.stringify(reply)}`);
    return reply;
  } catch (error) {
    record(name, codeOf(error));
    return null;
  }
}

async function run(): Promise<void> {
  const capabilities = (await probe("capabilities", () => host.call("firebase.core.capabilities", {}))) as {
    features?: string[];
  } | null;
  const started = Date.now();
  const unknown = await host.call("firebase.nope.call", {}).then(() => "resolved", codeOf);
  record("unknown", `${unknown} ${Date.now() - started < 1000 ? "at once" : "late"}`);
  await probe("configure", () => host.call("firebase.core.configure", { options: OPTIONS }));
  await probe("analytics", () => host.call("firebase.analytics.logEvent", { name: "probe", params: {} }));
  await probe("appInstanceId", () => host.call("firebase.analytics.appInstanceId", {}));
  await probe("sessionId", () => host.call("firebase.analytics.sessionId", {}));
  await probe("resetData", () => host.call("firebase.analytics.resetData", {}));
  await probe("sessionTimeout", () => host.call("firebase.analytics.setSessionTimeout", { ms: 1000 }));
  await probe("clientId", () => host.call("firebase.analytics.getGoogleAnalyticsClientId", {}));
  await probe("autoInit", () => host.call("firebase.messaging.setAutoInitEnabled", { enabled: false }));
  await probe("deliveryMetrics", () => host.call("firebase.messaging.setDeliveryMetricsExport", { enabled: true }));
  await probe("presentation", () =>
    host.call("firebase.messaging.setForegroundPresentation", { alert: true, badge: false, sound: false }),
  );
  const origin = /^(https?:\/\/[^/?#]+)/.exec(UrlScheme.url() ?? "")?.[1] ?? "";
  const callbackScheme = `${origin}${CALLBACK_PATH}`;
  await probe("popup", () =>
    host.call("firebase.auth.openSession", { url: `${callbackScheme}?code=probe`, callbackScheme }),
  );
  if (capabilities?.features?.includes("session")) {
    await probe("closed", () => host.call("firebase.auth.openSession", { url: `${origin}/close.html`, callbackScheme }));
  }
  console.log(`NSHFB-RESULT ${JSON.stringify({ webHost: outcomes })}`);
  lines.update((shown) => [...shown, "done"]);
}

void run();

mount(() => (
  <View style={{ flex: 1, padding: 8 }}>
    {lines().map((line) => (
      <Text style={{ fontSize: 10 }}>{line}</Text>
    ))}
  </View>
));
