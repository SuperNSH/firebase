import { type Probe } from "./call";

export const inAppMessaging: Probe<"inAppMessaging"> = {
  "firebase.inAppMessaging.triggerEvent": { name: "probe" },
  "firebase.inAppMessaging.setSuppressed": { suppressed: true },
  "firebase.inAppMessaging.setDataCollectionEnabled": { enabled: false },
  "firebase.inAppMessaging.status": {},
  "firebase.inAppMessaging.setCustomDisplay": { enabled: false },
  "firebase.inAppMessaging.report": { messageId: "none", action: "dismiss" },
};
