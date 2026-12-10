import { mount, signal, Text, View } from "nsh";
import { outcomeOf } from "./outcome";
import { probes } from "./probes";

const lines = signal<string[]>([]);
const done = signal(false);

async function run(): Promise<void> {
  const entries = Object.entries(probes);
  await Promise.all(
    entries.map(async ([name, probe]) => {
      const outcome = await outcomeOf(probe);
      console.log(`NSHFB-RESULT ${JSON.stringify({ name, outcome })}`);
      lines.update((shown) => [...shown, `${name} ${outcome}`]);
    }),
  );
  console.log(`NSHFB-RESULT ${JSON.stringify({ done: entries.length })}`);
  done.set(true);
}

void run();

mount(() => (
  <View style={{ flex: 1, padding: 8 }}>
    {lines().map((line) => (
      <Text style={{ fontSize: 10 }}>{line}</Text>
    ))}
    {done() ? <Text testID="smoke-done">done</Text> : null}
  </View>
));
