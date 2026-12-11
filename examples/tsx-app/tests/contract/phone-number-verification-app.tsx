import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getPhoneNumberVerification } from "nsh-firebase/phone-number-verification";
import { phoneNumberVerificationCases } from "./phone-number-verification-cases";
import { mountContract } from "./runner.app";

initializeApp(demoOptions());
mountContract(phoneNumberVerificationCases(getPhoneNumberVerification()));
