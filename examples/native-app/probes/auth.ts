import { interactive, type Probe } from "./call";

export const auth: Probe<"auth"> = {
  "firebase.auth.verifyPhone": { phoneNumber: "not a number" },
  "firebase.auth.appleSignIn": interactive,
  "firebase.auth.googleSignIn": interactive,
  "firebase.auth.gameCenter": interactive,
  "firebase.auth.playGames": interactive,
  "firebase.auth.openSession": { url: "https://example.com/", callbackScheme: "https" },
  "firebase.auth.providerSignIn": interactive,
  "firebase.auth.recaptcha": interactive,
  "firebase.auth.secureGet": { key: "nothing" },
  "firebase.auth.secureSet": interactive,
  "firebase.auth.secureDelete": interactive,
};
