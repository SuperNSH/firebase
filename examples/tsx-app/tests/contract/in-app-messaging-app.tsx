import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getInAppMessaging } from "nsh-firebase/in-app-messaging";
import { inAppMessagingCases } from "./in-app-messaging-cases";
import { mountContract } from "./runner.app";

initializeApp(demoOptions());
mountContract(inAppMessagingCases(getInAppMessaging()));
