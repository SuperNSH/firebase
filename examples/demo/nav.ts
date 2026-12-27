import { createNavStack } from "nsh/base";

export type Route =
  | { name: "home" }
  | { name: "auth" }
  | { name: "database" }
  | { name: "storage" }
  | { name: "firestore" }
  | { name: "functions" }
  | { name: "data-connect" }
  | { name: "ai" }
  | { name: "remote-config" }
  | { name: "installations" }
  | { name: "messaging" }
  | { name: "analytics" }
  | { name: "monitor" };

export const nav = createNavStack<Route>([{ name: "home" }]);
