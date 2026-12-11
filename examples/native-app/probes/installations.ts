import { interactive, type Probe } from "./call";

export const installations: Probe<"installations"> = {
  "firebase.installations.getId": {},
  "firebase.installations.getToken": {},
  "firebase.installations.delete": interactive,
};
