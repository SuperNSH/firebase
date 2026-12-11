import { FirebaseNative } from "nsh-firebase-native";
import { ask, outcome } from "./call";

async function inAppMessaging() {
  return {
    custom: await ask("firebase.inAppMessaging.setCustomDisplay", { enabled: true }),
    suppress: await ask("firebase.inAppMessaging.setSuppressed", { suppressed: true }),
    suppressed: await ask("firebase.inAppMessaging.status", {}),
    unsuppress: await ask("firebase.inAppMessaging.setSuppressed", { suppressed: false }),
    unsuppressed: await ask("firebase.inAppMessaging.status", {}),
    trigger: await ask("firebase.inAppMessaging.triggerEvent", { name: "nsh_probe" }),
    emptyTrigger: await ask("firebase.inAppMessaging.triggerEvent", { name: "" }),
    unknownMessage: await ask("firebase.inAppMessaging.report", { messageId: "nsh-probe-none", action: "click" }),
    builtIn: await ask("firebase.inAppMessaging.setCustomDisplay", { enabled: false }),
  };
}

async function appDistribution() {
  return {
    signedIn: await ask("firebase.appDistribution.isTesterSignedIn", {}),
    update: await ask("firebase.appDistribution.checkForUpdate", {}),
  };
}

async function phoneNumberVerification() {
  return {
    support: await ask("firebase.phoneNumberVerification.supportInfo", {}),
    firstSlot: await ask("firebase.phoneNumberVerification.supportInfo", { simSlot: 0 }),
    payload: await ask("firebase.phoneNumberVerification.digitalCredentialPayload", { nonce: "nsh-probe-nonce" }),
    exchange: await ask("firebase.phoneNumberVerification.exchangeCredential", { response: "{}" }),
  };
}

async function copyUri() {
  const path = `${process.dataDir}/extras-copy.bin`;
  const written = await outcome(() => FirebaseNative.writeFile(path, 0, new Uint8Array([1, 2, 3])));
  const copied = await ask("firebase.storage.copyUri", { uri: `file://${path}` });
  return {
    written,
    copied: "value" in copied ? { size: (copied.value as { size?: number }).size } : copied,
    missing: await ask("firebase.storage.copyUri", { uri: "content://dev.nsh.firebase.none/none" }),
    unsupported: await ask("firebase.storage.copyUri", { uri: "https://example.invalid/none" }),
  };
}

export async function extras() {
  const [iam, distribution, pnv, copy] = await Promise.all([
    inAppMessaging(),
    appDistribution(),
    phoneNumberVerification(),
    copyUri(),
  ]);
  return { inAppMessaging: iam, appDistribution: distribution, phoneNumberVerification: pnv, copyUri: copy };
}
