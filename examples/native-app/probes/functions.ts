import { type Probe } from "./call";

export const functions: Probe<"functions"> = {
  "firebase.functions.call": { name: "probe", data: { probe: true } },
};
