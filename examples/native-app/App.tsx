import { mount, signal, Text, View } from "nsh";
import { probe } from "./probes";

const line = signal("probing");

function report(part: object) {
  const text = JSON.stringify(part);
  if (line() === "probing") line.set(text);
  console.log(`NSHFB-PART ${text}`);
}

probe(report).then((result) => console.log(`NSHFB-RESULT ${JSON.stringify(result)}`));

mount(() => (
  <View class="flex-1 items-center justify-center bg-background p-6">
    <Text testID="result">{line()}</Text>
  </View>
));
