import {
  appleSignIn,
  gameCenterSignIn,
  googleSignIn,
  openSession,
  playGamesSignIn,
  providerSignIn,
  recaptcha,
  SecureStore,
  verifyPhone,
} from "nsh-firebase/auth";
import { mountContract, vectorArgs } from "./runner.app";

const store = new SecureStore();
const args = (call: string): never => vectorArgs<never>(`firebase.auth.${call}`);

mountContract([
  { name: "firebase.auth.verifyPhone", run: () => verifyPhone(args("verifyPhone"), { timeoutMs: 1_000 }) },
  { name: "firebase.auth.appleSignIn", run: () => appleSignIn(args("appleSignIn")) },
  { name: "firebase.auth.googleSignIn", run: () => googleSignIn(args("googleSignIn")) },
  { name: "firebase.auth.gameCenter", run: () => gameCenterSignIn() },
  { name: "firebase.auth.playGames", run: () => playGamesSignIn(args("playGames")) },
  { name: "firebase.auth.openSession", run: () => openSession(args("openSession")) },
  { name: "firebase.auth.providerSignIn", run: () => providerSignIn(args("providerSignIn")) },
  { name: "firebase.auth.recaptcha", run: () => recaptcha(args("recaptcha")) },
  { name: "firebase.auth.secureGet", run: () => store.get("greeting") },
  { name: "firebase.auth.secureSet", run: () => store.set("greeting", "hello") },
  { name: "firebase.auth.secureDelete", run: () => store.remove("greeting") },
]);
