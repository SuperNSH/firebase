import { type Probe } from "./call";

export const storage: Probe<"storage"> = {
  "firebase.storage.copyUri": { uri: "file:///nowhere" },
};
