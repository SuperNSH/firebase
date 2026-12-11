import { host, mount, signal, Text } from "nsh";
import { scenarios } from "./scenarios";

const line = signal("running");

mount(() => <Text testID="result">{line()}</Text>);

scenarios[String(host.params.scenario)]().then(
  (value) => line.set(JSON.stringify(value)),
  (error) => line.set(JSON.stringify(`threw ${error}`)),
);
