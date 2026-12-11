import { mount, signal, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  enableTestSession,
  exchangeCredentialResponseForPhoneNumber,
  getDigitalCredentialPayload,
  getPhoneNumberVerification,
  getVerificationSupportInfo,
  getVerifiedPhoneNumber,
  PnvErrorCode,
} from "nsh-firebase/phone-number-verification";
import { callReplies, codeOf, fakeNative, runScenarios } from "./messaging-fake";

const NAME = "firebase.phoneNumberVerification.";

initializeApp(demoOptions());
const native = fakeNative(["phoneNumberVerification"]);

const line = signal("running");
mount(() => <Text>{line()}</Text>);
void runScenarios({
  replies: async () => {
    const found: unknown[] = [];
    for (const reply of callReplies(`${NAME}verifiedNumber`)) {
      native.replies[`${NAME}verifiedNumber`] = reply;
      native.replies[`${NAME}exchangeCredential`] = reply;
      found.push(await getVerifiedPhoneNumber(), await exchangeCredentialResponseForPhoneNumber("response"));
    }
    return found;
  },
  support: async () => {
    native.calls.length = 0;
    const results = await getVerificationSupportInfo();
    return [results, [...native.calls], await getDigitalCredentialPayload("fake-nonce")];
  },
  refused: async () => [
    await codeOf(() => enableTestSession("")),
    await codeOf(() => getVerificationSupportInfo(-1)),
    await codeOf(() => getDigitalCredentialPayload("")),
    await codeOf(() => exchangeCredentialResponseForPhoneNumber("")),
    getPhoneNumberVerification().isSupported(),
    PnvErrorCode.CARRIER_NOT_SUPPORTED,
  ],
}).then((result) => line.set(result));
