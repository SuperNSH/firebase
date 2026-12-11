import { mount, signal, Text, View } from "nsh";
import { Monitor, instrumentFetch, nextEventId } from "nsh-firebase/monitor";

const LISTENER_FAILED = "a listener failed";

export function MonitorExerciseApp() {
  const line = signal("ready");
  const monitor = new Monitor();
  let heard = 0;
  monitor.subscribe(() => {
    throw new Error(LISTENER_FAILED);
  });
  monitor.subscribe(() => {
    heard += 1;
  });

  const fetchOnce = () => {
    instrumentFetch(monitor)("http://127.0.0.1:19000/todos.json")
      .then((response) => `status=${response.status}`)
      .catch((error: unknown) =>
        error instanceof Error && error.message === LISTENER_FAILED
          ? "rejected=listener"
          : "rejected=network",
      )
      .then((outcome) => line.set(`${outcome} recorded=${monitor.length} heard=${heard}`));
  };

  const ids = () => line.set(`ids: ${nextEventId()} ${nextEventId()}`);

  return (
    <View class="flex-1 gap-2 bg-background p-4">
      <Text testID="state">{line()}</Text>
      <View testID="fetch" role="button" onPress={fetchOnce} class="bg-primary p-2">
        <Text class="text-primary-foreground">fetch</Text>
      </View>
      <View testID="ids" role="button" onPress={ids} class="bg-primary p-2">
        <Text class="text-primary-foreground">ids</Text>
      </View>
    </View>
  );
}

mount(MonitorExerciseApp);
