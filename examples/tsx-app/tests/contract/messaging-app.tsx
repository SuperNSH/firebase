import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getMessaging } from "nsh-firebase/messaging";
import { messagingCases } from "./messaging-cases";
import { mountContract } from "./runner.app";

const VECTOR_IS_NOT_HEXADECIMAL = "firebase.messaging.setAPNSToken";

initializeApp(demoOptions());
mountContract(messagingCases(getMessaging()).filter(({ name }) => name !== VECTOR_IS_NOT_HEXADECIMAL));
