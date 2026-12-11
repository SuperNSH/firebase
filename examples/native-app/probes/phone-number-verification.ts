import { interactive, type Probe } from "./call";

export const phoneNumberVerification: Probe<"phoneNumberVerification"> = {
  "firebase.phoneNumberVerification.supportInfo": {},
  "firebase.phoneNumberVerification.verifiedNumber": interactive,
  "firebase.phoneNumberVerification.enableTestSession": { token: "none" },
  "firebase.phoneNumberVerification.digitalCredentialPayload": { nonce: "none" },
  "firebase.phoneNumberVerification.exchangeCredential": { response: "none" },
};
