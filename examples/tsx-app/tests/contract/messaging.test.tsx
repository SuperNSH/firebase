import { contractSuite } from "./runner";

contractSuite("messaging", "./messaging-app.tsx", { excluded: ["firebase.messaging.backgroundDone", "firebase.messaging.setAPNSToken"] });
