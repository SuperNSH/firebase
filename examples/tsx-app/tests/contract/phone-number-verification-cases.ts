import { vectorArgs, type ContractCase } from "./runner.app";
import type { PhoneNumberVerification } from "nsh-firebase/phone-number-verification";

const NAME = "firebase.phoneNumberVerification.";

export function phoneNumberVerificationCases(phone: PhoneNumberVerification): ContractCase[] {
  return [
    { name: `${NAME}supportInfo`, run: () => phone.supportInfo(vectorArgs<{ simSlot: number }>(`${NAME}supportInfo`).simSlot) },
    { name: `${NAME}verifiedNumber`, run: () => phone.verifiedNumber() },
    {
      name: `${NAME}enableTestSession`,
      run: () => phone.enableTestSession(vectorArgs<{ token: string }>(`${NAME}enableTestSession`).token),
    },
    {
      name: `${NAME}digitalCredentialPayload`,
      run: () => phone.digitalCredentialPayload(vectorArgs<{ nonce: string }>(`${NAME}digitalCredentialPayload`).nonce),
    },
    {
      name: `${NAME}exchangeCredential`,
      run: () => phone.exchangeCredential(vectorArgs<{ response: string }>(`${NAME}exchangeCredential`).response),
    },
  ];
}
