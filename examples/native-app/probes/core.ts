import { interactive, type Probe } from "./call";

export const core: Probe<"core"> = {
  "firebase.core.capabilities": {},
  "firebase.core.configure": interactive,
  "firebase.core.setAutomaticDataCollectionEnabled": { enabled: true },
  "firebase.core.playServices": {},
  "firebase.core.makePlayServicesAvailable": interactive,
  "firebase.core.isRunningInTestLab": {},
};
