import { mount, signal, Text, View } from "nsh";
import { FirebaseAnalyticsObserver, getAnalytics, type QueuedAnalytics } from "nsh-firebase/analytics";
import { deleteApp, demoOptions, initializeApp, useNative } from "nsh-firebase/core";

const COLLECTOR = "http://127.0.0.1:18742";

function StateApp() {
  const line = signal("0 ready");
  let runs = 0;
  const show = (text: string) => {
    runs += 1;
    line.set(`${runs} ${text}`);
  };
  const app = initializeApp(demoOptions());
  let analytics = getAnalytics(app, { collector: { endpoint: COLLECTOR } }) as QueuedAnalytics;

  const button = (id: string, run: () => unknown) => (
    <View
      testID={id}
      role="button"
      onPress={() => {
        Promise.resolve()
          .then(run)
          .then((value) => show(`${value ?? "ok"}`))
          .catch((error) => show(`${error.code ?? error.message}`));
      }}
    >
      <Text>{id}</Text>
    </View>
  );

  const moduleCalls: string[] = [];
  const installModule = () =>
    useNative({
      available: () => true,
      capabilities: () =>
        JSON.stringify({ protocol: 2, platform: "ios", products: ["analytics"], features: [], configured: true }),
      call: (name, json) => {
        if (name.startsWith("firebase.analytics.")) moduleCalls.push(`${name} ${json}`);
        return Promise.resolve("{}");
      },
      listen: () => () => {},
    });

  const observer = new FirebaseAnalyticsObserver({
    analytics,
    routeFilter: (route) => route !== "hidden",
  });

  return (
    <View>
      <Text testID="state">{line()}</Text>
      {button("event", () => analytics.logEvent("saved_event", { step: 1 }))}
      {button("second-client", () => {
        analytics = getAnalytics(app, { collector: { endpoint: COLLECTOR } }) as QueuedAnalytics;
      })}
      {button("flush", () => analytics.flush())}
      {button("user", async () => {
        await analytics.setUserId("user-7");
        await analytics.setUserProperty("plan", "pro");
        await analytics.setUserProperty("gone", "x");
        await analytics.setUserProperty("gone", null);
        await analytics.setDefaultEventParameters({ build: 7, step: 0 });
      })}
      {button("collect-off", () => analytics.setAnalyticsCollectionEnabled(false))}
      {button("collect-on", () => analytics.setAnalyticsCollectionEnabled(true))}
      {button("reset", () => analytics.resetAnalyticsData())}
      {button("short-session", () => analytics.setSessionTimeoutDuration(5_000))}
      {button("session", () => analytics.getSessionId())}
      {button("client", () => analytics.getAppInstanceId())}
      {button("deny", () => analytics.setConsent({ analyticsStorage: "denied" }))}
      {button("count", () => `${analytics.pending}/${analytics.dropped}`)}
      {button("debug", () => analytics.setDebugViewEnabled(true))}
      {button("delete", () => deleteApp(app))}
      {button("observe", () => {
        observer.onChange({ routes: ["home"] });
        observer.onChange({ routes: ["home", "cart"] });
        observer.onChange({ routes: ["home", "cart"] });
        observer.onChange({ routes: ["home", "hidden"] });
        observer.onChange({ routes: ["home"] });
      })}
      {button("module", () => {
        installModule();
        analytics = getAnalytics(app, {
          mp: { baseUrl: COLLECTOR, apiSecret: "fake", measurementId: "G-FAKE" },
        }) as QueuedAnalytics;
      })}
      {button("mp", () => {
        analytics = getAnalytics(app, {
          mp: { baseUrl: COLLECTOR, apiSecret: "fake", measurementId: "G-FAKE" },
        }) as QueuedAnalytics;
      })}
      {button("module-calls", () => moduleCalls.join("\n"))}
    </View>
  );
}

mount(StateApp);
