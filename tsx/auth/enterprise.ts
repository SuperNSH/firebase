import { isNativeSupported, nativeCall } from "../core";
import { listOf, type Reply, textOf } from "./wire";

const CALL = "firebase.auth.recaptcha";

export interface Action {
  name: string;
  field: "captchaResponse" | "captchaResp";
}

export function actionOf(operation: string, body: Reply): Action | null {
  if (operation === "accounts:signInWithPassword") return { name: "signInWithPassword", field: "captchaResponse" };
  if (operation === "accounts:signUp" && body.password !== undefined) {
    return { name: "signUpPassword", field: "captchaResponse" };
  }
  if (operation === "accounts:sendOobCode") return { name: "getOobCode", field: "captchaResp" };
  return null;
}

export function canSolve(): Promise<boolean> {
  return isNativeSupported(CALL);
}

export async function withToken(body: Reply, siteKey: string, { name, field }: Action): Promise<Reply> {
  const { token } = await nativeCall(CALL, { siteKey, action: name, enterprise: true });
  return { ...body, [field]: token, clientType: "CLIENT_TYPE_WEB", recaptchaVersion: "RECAPTCHA_ENTERPRISE" };
}

export function configOf(reply: Reply) {
  const siteKey = textOf(reply, "recaptchaKey")?.split("/").pop() || null;
  let passwordChecked = false;
  let passwordEnforced = false;
  let othersEnforced = false;
  for (const state of listOf(reply, "recaptchaEnforcementState")) {
    const provider = textOf(state, "provider");
    if (provider === null) continue;
    const enforced = state.enforcementState === "ENFORCE";
    if (provider === "EMAIL_PASSWORD_PROVIDER") {
      passwordEnforced = enforced;
      passwordChecked = enforced || state.enforcementState === "AUDIT";
    } else {
      othersEnforced ||= enforced;
    }
  }
  return { siteKey, passwordChecked, passwordEnforced, othersEnforced };
}
