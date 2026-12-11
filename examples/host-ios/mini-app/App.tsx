import { host, mount, signal, Text, View } from "nsh";

function App() {
  const lines = signal<string[]>([]);
  const add = (line: string) => lines.set([...lines(), line]);

  host.on("firebase.messaging.press", (event) => {
    add(`press ${(event as { id: string }).id}`);
  });
  host.on("firebase.messaging.tokenRefreshed", (event) => {
    add(`token refreshed ${(event as { token: string }).token}`);
  });
  host.on("firebase.messaging.message", (event) => {
    const message = event as { messageId?: string; notification?: { title?: string } };
    add(`message ${message.messageId ?? "(no id)"} ${message.notification?.title ?? ""}`);
  });

  const probe = async () => {
    try {
      const token = (await host.call("firebase.messaging.token")) as { token: string };
      add(`token ${token.token}`);
    } catch (error) {
      add(`token failed: ${(error as { message?: string }).message ?? String(error)}`);
    }
    const permission = (await host.call("firebase.messaging.permission")) as {
      permission: string;
    };
    add(`permission ${permission.permission}`);
    await host.call("firebase.analytics.logEvent", {
      name: "mini_app_open",
      params: { tier: "native-host" },
    });
    await host.call("firebase.analytics.logScreenView", { screenName: "mini", screenClass: "App" });
    const trace = (await host.call("firebase.perf.startTrace", { name: "mini_boot" })) as {
      id: string;
    };
    await host.call("firebase.perf.stopTrace", { id: trace.id });
    const metric = (await host.call("firebase.perf.recordHttpMetric", {
      url: "https://demo-nsh.firebaseio.com/.json",
      method: "GET",
      status: 200,
      durationMs: 120,
      requestBytes: 12,
      responseBytes: 3456,
    })) as { recorded: boolean };
    add(`analytics + perf recorded (${metric.recorded})`);
  };

  const askPermission = async () => {
    const result = (await host.call("firebase.messaging.requestPermission")) as {
      permission: string;
    };
    add(`permission ${result.permission}`);
  };

  const showNotification = async () => {
    const shown = (await host.call("firebase.messaging.show", {
      id: "mini-1",
      title: "From the mini app",
      body: "Shown through UNUserNotificationCenter",
    })) as { shown: boolean };
    add(`show ${shown.shown}`);
  };

  return (
    <View class="flex-1 gap-3 p-4">
      <Text class="text-lg font-bold">nsh-firebase mini app</Text>
      <Text role="button" class="bg-primary text-primary-foreground rounded px-3 py-2 self-start" onPress={probe}>
        Probe handlers
      </Text>
      <Text role="button" class="bg-muted text-foreground rounded px-3 py-2 self-start" onPress={askPermission}>
        Request permission
      </Text>
      <Text role="button" class="bg-muted text-foreground rounded px-3 py-2 self-start" onPress={showNotification}>
        Show a notification
      </Text>
      <Each of={lines()}>
        {(line) => <Text class="text-xs text-muted-foreground">{line()}</Text>}
      </Each>
    </View>
  );
}

mount(App);
