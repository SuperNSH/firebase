import { FirebaseNative } from "nsh-firebase-native";
import { ask, type Outcome } from "./call";

const LIMIT_MS = 45_000;
const CARRY_A_MESSAGE = ["firebase.messaging.message", "firebase.messaging.press", "firebase.messaging.backgroundMessage"];

FirebaseNative.listen((event, json) => {
  if (!CARRY_A_MESSAGE.includes(event)) return;
  const payload = JSON.parse(json) as { id?: string; messageId?: string; message?: { messageId?: string } };
  const messageId = event === "firebase.messaging.message" ? payload.messageId : payload.message?.messageId;
  console.log(`NSHFB-PUSH ${JSON.stringify({ event, messageId: messageId ?? null })}`);
  if (event === "firebase.messaging.backgroundMessage" && payload.id) {
    void ask("firebase.messaging.backgroundDone", { id: payload.id, result: "noData" });
  }
});

function bounded(work: Promise<Outcome>): Promise<Outcome> {
  const hung = new Promise<Outcome>((settle) => setTimeout(() => settle({ code: "probe/hung" }), LIMIT_MS));
  return Promise.race([work, hung]);
}

function withoutToken(outcome: Outcome): Outcome {
  return "value" in outcome ? { value: { token: "present" } } : outcome;
}

export async function push() {
  const [token, register, registered, initialMessage, backgroundDone, badBackground] = await Promise.all([
    bounded(ask("firebase.messaging.token", {})).then(withoutToken),
    bounded(ask("firebase.messaging.registerForRemoteMessages", {})),
    bounded(ask("firebase.messaging.isRegisteredForRemoteMessages", {})),
    bounded(ask("firebase.messaging.initialMessage", {})),
    bounded(ask("firebase.messaging.backgroundDone", { id: "probe-unknown", result: "noData" })),
    bounded(ask("firebase.messaging.backgroundDone", { id: "probe-unknown", result: "later" as "noData" })),
  ]);
  return { token, register, registered, initialMessage, backgroundDone, badBackground };
}
