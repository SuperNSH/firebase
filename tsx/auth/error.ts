import { FirebaseError } from "../core/error";

export const AUTH_CODES = {
  emailAlreadyInUse: "auth/email-already-in-use",
  userNotFound: "auth/user-not-found",
  wrongPassword: "auth/wrong-password",
  invalidCredential: "auth/invalid-credential",
  invalidEmail: "auth/invalid-email",
  weakPassword: "auth/weak-password",
  userDisabled: "auth/user-disabled",
  operationNotAllowed: "auth/operation-not-allowed",
  tooManyRequests: "auth/too-many-requests",
  invalidCustomToken: "auth/invalid-custom-token",
  customTokenMismatch: "auth/custom-token-mismatch",
  invalidRefreshToken: "auth/invalid-refresh-token",
  userTokenExpired: "auth/user-token-expired",
  projectNotFound: "auth/project-not-found",
  invalidApiKey: "auth/invalid-api-key",
  invalidArgument: "auth/invalid-argument",
  noCurrentUser: "auth/no-current-user",
  refreshInProgress: "auth/refresh-in-progress",
  invalidResponse: "auth/invalid-response",
  internalError: "auth/internal-error",
  requestFailed: "auth/request-failed",
  accountExistsWithDifferentCredential: "auth/account-exists-with-different-credential",
  adminRestrictedOperation: "auth/admin-restricted-operation",
  authDomainConfigRequired: "auth/auth-domain-config-required",
  appNotAuthorized: "auth/app-not-authorized",
  captchaCheckFailed: "auth/captcha-check-failed",
  codeExpired: "auth/code-expired",
  configurationNotFound: "auth/configuration-not-found",
  credentialAlreadyInUse: "auth/credential-already-in-use",
  emailChangeNeedsVerification: "auth/email-change-needs-verification",
  expiredActionCode: "auth/expired-action-code",
  invalidActionCode: "auth/invalid-action-code",
  invalidAppCredential: "auth/invalid-app-credential",
  invalidContinueUri: "auth/invalid-continue-uri",
  invalidDynamicLinkDomain: "auth/invalid-dynamic-link-domain",
  invalidEmulatorScheme: "auth/invalid-emulator-scheme",
  invalidHostingLinkDomain: "auth/invalid-hosting-link-domain",
  invalidMultiFactorSession: "auth/invalid-multi-factor-session",
  invalidMessagePayload: "auth/invalid-message-payload",
  invalidPhoneNumber: "auth/invalid-phone-number",
  invalidProviderId: "auth/invalid-provider-id",
  invalidRecaptchaAction: "auth/invalid-recaptcha-action",
  invalidRecaptchaToken: "auth/invalid-recaptcha-token",
  invalidRecipientEmail: "auth/invalid-recipient-email",
  invalidSender: "auth/invalid-sender",
  invalidTenantId: "auth/invalid-tenant-id",
  invalidUserToken: "auth/invalid-user-token",
  invalidVerificationCode: "auth/invalid-verification-code",
  invalidVerificationId: "auth/invalid-verification-id",
  loginBlocked: "auth/login-blocked",
  missingAndroidPackageName: "auth/missing-android-pkg-name",
  missingAppCredential: "auth/missing-app-credential",
  missingContinueUri: "auth/missing-continue-uri",
  missingEmail: "auth/missing-email",
  missingIosBundleId: "auth/missing-ios-bundle-id",
  missingMultiFactorInfo: "auth/missing-multi-factor-info",
  missingMultiFactorSession: "auth/missing-multi-factor-session",
  missingOrInvalidNonce: "auth/missing-or-invalid-nonce",
  missingPassword: "auth/missing-password",
  missingPhoneNumber: "auth/missing-phone-number",
  missingRecaptchaToken: "auth/missing-recaptcha-token",
  missingVerificationCode: "auth/missing-verification-code",
  missingVerificationId: "auth/missing-verification-id",
  multiFactorAuthRequired: "auth/multi-factor-auth-required",
  multiFactorInfoNotFound: "auth/multi-factor-info-not-found",
  noSuchProvider: "auth/no-such-provider",
  passwordDoesNotMeetRequirements: "auth/password-does-not-meet-requirements",
  providerAlreadyLinked: "auth/provider-already-linked",
  quotaExceeded: "auth/quota-exceeded",
  recaptchaNotEnabled: "auth/recaptcha-not-enabled",
  requiresRecentLogin: "auth/requires-recent-login",
  secondFactorAlreadyInUse: "auth/second-factor-already-in-use",
  secondFactorLimitExceeded: "auth/second-factor-limit-exceeded",
  tenantIdMismatch: "auth/tenant-id-mismatch",
  unauthorizedContinueUri: "auth/unauthorized-continue-uri",
  unsupportedFirstFactor: "auth/unsupported-first-factor",
  unsupportedTenantOperation: "auth/unsupported-tenant-operation",
  unverifiedEmail: "auth/unverified-email",
  userMismatch: "auth/user-mismatch",
} as const;

type CodeName = keyof typeof AUTH_CODES;

const WIRE: Record<string, readonly [CodeName, string]> = {
  EMAIL_EXISTS: ["emailAlreadyInUse", "that email is already registered; sign in instead"],
  EMAIL_NOT_FOUND: ["userNotFound", "no account with that email"],
  USER_NOT_FOUND: ["userNotFound", "no such account on the server"],
  INVALID_PASSWORD: ["wrongPassword", "that password is wrong for the account"],
  INVALID_LOGIN_CREDENTIALS: ["invalidCredential", "the server rejected those credentials"],
  INVALID_IDP_RESPONSE: ["invalidCredential", "the server rejected those credentials"],
  INVALID_CREDENTIAL_OR_PROVIDER_ID: ["invalidCredential", "the server rejected those credentials"],
  INVALID_PENDING_TOKEN: ["invalidCredential", "the server rejected those credentials"],
  INVALID_TEMPORARY_PROOF: ["invalidCredential", "the server rejected those credentials"],
  INVALID_EMAIL: ["invalidEmail", "that email is not a valid address"],
  INVALID_IDENTIFIER: ["invalidEmail", "that email is not a valid address"],
  MISSING_EMAIL: ["missingEmail", "the request needs an email"],
  MISSING_PASSWORD: ["missingPassword", "the request needs a password"],
  WEAK_PASSWORD: ["weakPassword", "that password is too weak"],
  PASSWORD_DOES_NOT_MEET_REQUIREMENTS: ["passwordDoesNotMeetRequirements", "that password does not meet the project's policy"],
  USER_DISABLED: ["userDisabled", "that account is disabled"],
  OPERATION_NOT_ALLOWED: ["operationNotAllowed", "the sign-in provider is not enabled for this project"],
  PASSWORD_LOGIN_DISABLED: ["operationNotAllowed", "the sign-in provider is not enabled for this project"],
  TOO_MANY_ATTEMPTS_TRY_LATER: ["tooManyRequests", "too many attempts from this client; try again later"],
  RESET_PASSWORD_EXCEED_LIMIT: ["tooManyRequests", "too many attempts from this client; try again later"],
  QUOTA_EXCEEDED: ["quotaExceeded", "the project's quota for this operation is used up"],
  INVALID_CUSTOM_TOKEN: ["invalidCustomToken", "the server did not accept that token"],
  MISSING_CUSTOM_TOKEN: ["invalidCustomToken", "the server did not accept that token"],
  CREDENTIAL_MISMATCH: ["customTokenMismatch", "that token was minted for another project"],
  INVALID_REFRESH_TOKEN: ["invalidRefreshToken", "the refresh token is not one this project issued"],
  INVALID_GRANT_TYPE: ["invalidRefreshToken", "the refresh token is not one this project issued"],
  MISSING_REFRESH_TOKEN: ["invalidRefreshToken", "the refresh token is not one this project issued"],
  TOKEN_EXPIRED: ["userTokenExpired", "the session expired server-side; sign in again"],
  INVALID_ID_TOKEN: ["invalidUserToken", "the server does not accept this session's token"],
  MISSING_ID_TOKEN: ["invalidUserToken", "the server does not accept this session's token"],
  CREDENTIAL_TOO_OLD_LOGIN_AGAIN: ["requiresRecentLogin", "this needs a recent sign-in; reauthenticate first"],
  FEDERATED_USER_ID_ALREADY_LINKED: ["credentialAlreadyInUse", "that credential belongs to another account"],
  PHONE_NUMBER_EXISTS: ["credentialAlreadyInUse", "that phone number belongs to another account"],
  PROVIDER_ALREADY_LINKED: ["providerAlreadyLinked", "the account already has that provider"],
  NO_SUCH_PROVIDER: ["noSuchProvider", "the account does not have that provider"],
  PROJECT_NUMBER_MISMATCH: ["projectNotFound", "the API key names another project"],
  PROJECT_NOT_FOUND: ["projectNotFound", "the project does not exist"],
  INVALID_API_KEY: ["invalidApiKey", "the API key is not valid"],
  CONFIGURATION_NOT_FOUND: ["configurationNotFound", "Authentication is not set up for this project"],
  ADMIN_ONLY_OPERATION: ["adminRestrictedOperation", "only an administrator may do this"],
  EXPIRED_OOB_CODE: ["expiredActionCode", "that action code has expired"],
  INVALID_OOB_CODE: ["invalidActionCode", "that action code is wrong or already used"],
  MISSING_OOB_CODE: ["invalidActionCode", "that action code is wrong or already used"],
  EMAIL_CHANGE_NEEDS_VERIFICATION: ["emailChangeNeedsVerification", "a multi-factor account must verify its new email first"],
  INVALID_MESSAGE_PAYLOAD: ["invalidMessagePayload", "the project's email template is not valid"],
  INVALID_SENDER: ["invalidSender", "the project's email sender is not valid"],
  INVALID_RECIPIENT_EMAIL: ["invalidRecipientEmail", "the email could not be sent to that address"],
  MISSING_CONTINUE_URI: ["missingContinueUri", "the request needs a continue URL"],
  INVALID_CONTINUE_URI: ["invalidContinueUri", "the continue URL is not valid"],
  UNAUTHORIZED_DOMAIN: ["unauthorizedContinueUri", "the continue URL's domain is not authorized for this project"],
  MISSING_ANDROID_PACKAGE_NAME: ["missingAndroidPackageName", "the action code settings need an Android package name"],
  MISSING_IOS_BUNDLE_ID: ["missingIosBundleId", "the action code settings need an iOS bundle id"],
  INVALID_DYNAMIC_LINK_DOMAIN: ["invalidDynamicLinkDomain", "the dynamic link domain is not set up for this project"],
  INVALID_HOSTING_LINK_DOMAIN: ["invalidHostingLinkDomain", "the link domain is not set up for this project"],
  INVALID_PHONE_NUMBER: ["invalidPhoneNumber", "that phone number is not valid"],
  MISSING_PHONE_NUMBER: ["missingPhoneNumber", "the request needs a phone number"],
  INVALID_CODE: ["invalidVerificationCode", "that code is wrong"],
  MISSING_CODE: ["missingVerificationCode", "the request needs a verification code"],
  INVALID_SESSION_INFO: ["invalidVerificationId", "that verification id is not valid"],
  MISSING_SESSION_INFO: ["missingVerificationId", "the request needs a verification id"],
  SESSION_EXPIRED: ["codeExpired", "that code has expired; send a new one"],
  CAPTCHA_CHECK_FAILED: ["captchaCheckFailed", "the reCAPTCHA check failed"],
  MISSING_RECAPTCHA_TOKEN: ["missingRecaptchaToken", "the project requires a reCAPTCHA token for this"],
  INVALID_RECAPTCHA_TOKEN: ["invalidRecaptchaToken", "the reCAPTCHA token is not valid"],
  INVALID_RECAPTCHA_ACTION: ["invalidRecaptchaAction", "the reCAPTCHA token is for another action"],
  RECAPTCHA_NOT_ENABLED: ["recaptchaNotEnabled", "reCAPTCHA is not enabled for this project"],
  INVALID_APP_CREDENTIAL: ["invalidAppCredential", "the app verification is not valid"],
  MISSING_APP_CREDENTIAL: ["missingAppCredential", "the request needs an app verification"],
  INVALID_APP_ID: ["appNotAuthorized", "this app may not use the project"],
  APP_NOT_AUTHORIZED: ["appNotAuthorized", "this app may not use the project"],
  INVALID_CERT_HASH: ["appNotAuthorized", "this app may not use the project"],
  INVALID_PROVIDER_ID: ["invalidProviderId", "that provider id is not valid"],
  MISSING_OR_INVALID_NONCE: ["missingOrInvalidNonce", "the nonce does not match the ID token"],
  INVALID_TENANT_ID: ["invalidTenantId", "that tenant does not exist"],
  TENANT_NOT_FOUND: ["invalidTenantId", "that tenant does not exist"],
  TENANT_ID_MISMATCH: ["tenantIdMismatch", "that session belongs to another tenant"],
  UNSUPPORTED_TENANT_OPERATION: ["unsupportedTenantOperation", "a tenant cannot do this"],
  BLOCKING_FUNCTION_ERROR_RESPONSE: ["internalError", "a blocking function refused the request"],
  MFA_ENROLLMENT_NOT_FOUND: ["multiFactorInfoNotFound", "the account has no such second factor"],
  MISSING_MFA_ENROLLMENT_ID: ["missingMultiFactorInfo", "the request names no second factor"],
  MISSING_MFA_PENDING_CREDENTIAL: ["missingMultiFactorSession", "the request has no multi-factor session"],
  INVALID_MFA_PENDING_CREDENTIAL: ["invalidMultiFactorSession", "the multi-factor session is not valid"],
  SECOND_FACTOR_EXISTS: ["secondFactorAlreadyInUse", "that second factor is already enrolled"],
  SECOND_FACTOR_LIMIT_EXCEEDED: ["secondFactorLimitExceeded", "the account has too many second factors"],
  UNSUPPORTED_FIRST_FACTOR: ["unsupportedFirstFactor", "this sign-in method cannot have a second factor"],
  UNVERIFIED_EMAIL: ["unverifiedEmail", "verify the account's email first"],
};

const GOOGLE_API_KEY_REFUSAL = /^API key (not valid|expired)/;

export class AuthError extends FirebaseError {
  readonly customData: AuthErrorData;

  constructor(code: string, message: string, customData: AuthErrorData) {
    super(code, message);
    this.name = "AuthError";
    this.customData = customData;
  }
}

export interface AuthErrorData {
  appName: string;
  email?: string;
  phoneNumber?: string;
  tenantId?: string;
  operationType?: string;
}

export function authError(code: CodeName, message: string): FirebaseError {
  return new FirebaseError(AUTH_CODES[code], message);
}

export function isSessionLost(code: string): boolean {
  return isSessionRefused(code) || code === AUTH_CODES.invalidRefreshToken || code === AUTH_CODES.userNotFound;
}

export function isSessionRefused(code: string): boolean {
  return code === AUTH_CODES.userTokenExpired || code === AUTH_CODES.userDisabled;
}

export function wireError(status: number, message: string): FirebaseError {
  const wire = (message.split(":")[0] ?? message).trim();
  const known = WIRE[wire];
  if (known) return new FirebaseError(AUTH_CODES[known[0]], `${known[1]} (${wire})`);
  if (GOOGLE_API_KEY_REFUSAL.test(message)) return authError("invalidApiKey", "the API key is not valid");
  const shown = /^[A-Z][A-Z0-9_]*$/.test(wire) ? ` (${wire})` : "";
  if (status >= 500) return authError("internalError", `the auth server failed${shown}`);
  return authError("requestFailed", `the auth server refused the request${shown}`);
}

export function wireErrorMessage(body: string): string | null {
  try {
    const reply = JSON.parse(body) as { error?: { message?: unknown } } | null;
    const message = reply?.error?.message;
    return typeof message === "string" ? message : null;
  } catch {
    return null;
  }
}
