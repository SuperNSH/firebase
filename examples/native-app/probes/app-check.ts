import { type Probe } from "./call";

export const appCheck: Probe<"appCheck"> = {
  "firebase.appCheck.activate": { provider: "debug", debugToken: "00000000-0000-4000-8000-000000000000", autoRefresh: false },
  "firebase.appCheck.getToken": {},
  "firebase.appCheck.setAutoRefresh": { enabled: false },
};
