import { mount, signal, Text, View } from "nsh";
import { probe } from "./probes/spike";

if (Date.now() > 0) throw new Error("deliberate launch failure");

const line = signal("probing");

probe().then((result) => {
  const text = JSON.stringify(result);
  console.log(`NSHFB-RESULT ${text}`);
  line.set(text);
});

mount(() => (
  <View class="flex-1 items-center justify-center bg-background p-6">
    <Text testID="result">{line()}</Text>
  </View>
));
