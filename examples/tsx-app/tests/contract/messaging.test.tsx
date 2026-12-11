import { contractSuite } from "./runner";

const ELSEWHERE = ["firebase.messaging.backgroundDone", "firebase.messaging.setAPNSToken"];

contractSuite("messaging", "./messaging-app.tsx", {
  platform: "ios",
  excluded: [...ELSEWHERE, "firebase.messaging.isNotificationDelegation"],
});
contractSuite("messaging", "./messaging-app.tsx", {
  platform: "android",
  excluded: [...ELSEWHERE, "firebase.messaging.getAPNSToken"],
});
