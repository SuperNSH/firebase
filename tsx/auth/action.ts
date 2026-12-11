import { ActionCodeOperation } from "./constants";
import { authError } from "./error";
import type { MultiFactorInfo } from "./mfa";
import { factorOf } from "./user";
import { textOf, type Reply } from "./wire";

export type ActionCodeOperationName = (typeof ActionCodeOperation)[keyof typeof ActionCodeOperation];

export interface ActionCodeSettings {
  url: string;
  handleCodeInApp?: boolean;
  android?: { packageName: string; installApp?: boolean; minimumVersion?: string };
  iOS?: { bundleId: string };
  dynamicLinkDomain?: string;
  linkDomain?: string;
}

export interface ActionCodeInfo {
  operation: ActionCodeOperationName;
  data: {
    email?: string | null;
    previousEmail?: string | null;
    multiFactorInfo?: MultiFactorInfo | null;
  };
}

const OPERATION_BY_MODE: Record<string, ActionCodeOperationName> = {
  recoverEmail: "RECOVER_EMAIL",
  resetPassword: "PASSWORD_RESET",
  signIn: "EMAIL_SIGNIN",
  verifyEmail: "VERIFY_EMAIL",
  verifyAndChangeEmail: "VERIFY_AND_CHANGE_EMAIL",
  revertSecondFactorAddition: "REVERT_SECOND_FACTOR_ADDITION",
};

function queryOf(url: string): Record<string, string> {
  const start = url.indexOf("?");
  if (start < 0) return {};
  const hash = url.indexOf("#", start);
  const query = url.slice(start + 1, hash < 0 ? url.length : hash);
  const fields: Record<string, string> = {};
  for (const part of query.split("&")) {
    if (part === "") continue;
    const at = part.indexOf("=");
    const name = decodeURIComponent(at < 0 ? part : part.slice(0, at));
    fields[name] = decodeURIComponent(at < 0 ? "" : part.slice(at + 1).replace(/\+/g, " "));
  }
  return fields;
}

function innerLink(url: string): string {
  const outer = queryOf(url);
  const link = outer.link;
  const deep = link ? queryOf(link).deep_link_id : undefined;
  const iosDeep = outer.deep_link_id;
  const iosLink = iosDeep ? queryOf(iosDeep).link : undefined;
  return iosLink || iosDeep || deep || link || url;
}

export class ActionCodeURL {
  private constructor(
    readonly apiKey: string,
    readonly code: string,
    readonly operation: ActionCodeOperationName,
    readonly continueUrl: string | null,
    readonly languageCode: string | null,
    readonly tenantId: string | null,
  ) {}

  static parseLink(link: string): ActionCodeURL | null {
    try {
      const { apiKey, oobCode, mode = "", continueUrl, lang, tenantId } = queryOf(innerLink(link));
      const operation = OPERATION_BY_MODE[mode];
      if (!apiKey || !oobCode || !operation) return null;
      return new ActionCodeURL(apiKey, oobCode, operation, continueUrl ?? null, lang ?? null, tenantId ?? null);
    } catch {
      return null;
    }
  }
}

export function parseActionCodeURL(link: string): ActionCodeURL | null {
  return ActionCodeURL.parseLink(link);
}

export function settingsBody(settings: ActionCodeSettings | null | undefined): Reply {
  if (!settings) return {};
  if (!settings.url) throw authError("invalidContinueUri", "the action code settings need a url");
  if (settings.iOS && !settings.iOS.bundleId) {
    throw authError("missingIosBundleId", "the action code settings need an iOS bundle id");
  }
  if (settings.android && !settings.android.packageName) {
    throw authError("missingAndroidPackageName", "the action code settings need an Android package name");
  }
  return {
    continueUrl: settings.url,
    canHandleCodeInApp: settings.handleCodeInApp === true,
    ...(settings.dynamicLinkDomain ? { dynamicLinkDomain: settings.dynamicLinkDomain } : {}),
    ...(settings.linkDomain ? { linkDomain: settings.linkDomain } : {}),
    ...(settings.iOS ? { iOSBundleId: settings.iOS.bundleId } : {}),
    ...(settings.android
      ? {
          androidPackageName: settings.android.packageName,
          androidInstallApp: settings.android.installApp === true,
          ...(settings.android.minimumVersion
            ? { androidMinimumVersionCode: settings.android.minimumVersion }
            : {}),
        }
      : {}),
  };
}

export function actionCodeInfo(reply: Reply): ActionCodeInfo {
  const operation = textOf(reply, "requestType");
  if (operation === null || !(operation in ActionCodeOperation)) {
    throw authError("invalidResponse", "the reply names no known action");
  }
  const changes = operation === "VERIFY_AND_CHANGE_EMAIL";
  const factor = typeof reply.mfaInfo === "object" && reply.mfaInfo !== null ? (reply.mfaInfo as Reply) : null;
  return {
    operation: operation as ActionCodeOperationName,
    data: {
      email: textOf(reply, changes ? "newEmail" : "email"),
      previousEmail: textOf(reply, changes ? "email" : "newEmail"),
      multiFactorInfo: factor === null ? null : factorOf(factor),
    },
  };
}
