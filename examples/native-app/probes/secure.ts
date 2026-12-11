import { ask } from "./call";

const key = "probe";

export async function secure() {
  return {
    set: await ask("firebase.auth.secureSet", { key, value: "kept" }),
    get: await ask("firebase.auth.secureGet", { key }),
    delete: await ask("firebase.auth.secureDelete", { key }),
    gone: await ask("firebase.auth.secureGet", { key }),
  };
}
