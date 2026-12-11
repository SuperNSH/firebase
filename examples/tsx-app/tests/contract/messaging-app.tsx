import { platform } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getMessaging } from "nsh-firebase/messaging";
import { messagingCases } from "./messaging-cases";
import { mountContract } from "./runner.app";

const VECTOR_IS_NOT_HEXADECIMAL = "firebase.messaging.setAPNSToken";
const ANSWERED_WITHOUT_A_CALL =
  platform.os === "android" ? "firebase.messaging.getAPNSToken" : "firebase.messaging.isNotificationDelegation";

initializeApp(demoOptions());
mountContract(
  messagingCases(getMessaging()).filter(
    ({ name }) => name !== VECTOR_IS_NOT_HEXADECIMAL && name !== ANSWERED_WITHOUT_A_CALL,
  ),
);
