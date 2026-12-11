import { mount, signal, Text, View } from "nsh";
import { outcomeOf } from "./outcome";
import { lateNative, probes } from "./probes";

const lines = signal<string[]>([]);
const done = signal(false);

async function report(name: string, probe: () => unknown): Promise<void> {
  const outcome = await outcomeOf(probe);
  console.log(`NSHFB-RESULT ${JSON.stringify({ name, outcome })}`);
  lines.update((shown) => [...shown, `${name} ${outcome}`]);
}

async function run(): Promise<void> {
  const entries = Object.entries(probes);
  await Promise.all(entries.map(([name, probe]) => report(name, probe)));
  await report("native.late", lateNative);
  console.log(`NSHFB-RESULT ${JSON.stringify({ done: entries.length + 1 })}`);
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
