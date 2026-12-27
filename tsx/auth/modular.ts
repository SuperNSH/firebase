import { locale, platform } from "nsh";

import { type FirebaseApp, getApp } from "../core";
import { type ActionCodeInfo, actionCodeInfo, type ActionCodeSettings, ActionCodeURL, settingsBody } from "./action";
import { type AdditionalUserInfo, Auth, authOf, type NextOrObserver, type Unsubscribe, type UserCredential } from "./auth";
import { type AuthCredential, type PhoneAuthCredential, toAuthCredential } from "./credentials";
import { canSolve } from "./enterprise";
import { authError } from "./error";
import { resolverOf } from "./failure";
import { type MultiFactorResolver, MultiFactorUser } from "./mfa";
import { nativeProviderCredential } from "./native";
import { type ApplicationVerifier, type ConfirmationResult, sendConfirmation } from "./phone";
import { type AuthProvider, EmailAuthProvider } from "./providers";
import { type KeyValueStore, type Persistence, StorageStore } from "./store";
import type { Credential, IdTokenResult, User } from "./user";
import { webProviderCredential } from "./web";
import type { Reply } from "./wire";

export interface AuthDependencies {
  persistence?: Persistence | Persistence[] | KeyValueStore;
}

function storeOf(persistence: AuthDependencies["persistence"]): KeyValueStore {
  const first = Array.isArray(persistence) ? persistence[0] : persistence;
  if (first === undefined) return new StorageStore();
  return "store" in first ? first.store() : first;
}

export function getAuth(app: FirebaseApp = getApp()): Auth {
  return authOf(app) ?? new Auth(app);
}

export function initializeAuth(app: FirebaseApp, dependencies: AuthDependencies = {}): Auth {
  return authOf(app) ?? new Auth(app, storeOf(dependencies.persistence));
}

export function connectAuthEmulator(auth: Auth, url: string, options?: { disableWarnings?: boolean }): void {
  auth.useEmulator(url, options);
}

export function setPersistence(auth: Auth, persistence: Persistence | KeyValueStore): Promise<void> {
  return auth.setStore(storeOf(persistence));
}

export function useUserAccessGroup(auth: Auth, userAccessGroup: string | null): Promise<void> {
  return auth.useUserAccessGroup(userAccessGroup);
}

export async function setLanguageCode(auth: Auth, languageCode: string | null): Promise<void> {
  auth.languageCode = languageCode;
}

export function useDeviceLanguage(auth: Auth): void {
  auth.languageCode = locale();
}

export async function getCustomAuthDomain(auth: Auth): Promise<string> {
  return auth.customAuthDomain ?? `${auth.app.options.projectId}.firebaseapp.com`;
}

export function onAuthStateChanged(auth: Auth, next: NextOrObserver<User | null>): Unsubscribe {
  return auth.onAuthStateChanged(next);
}

export function onIdTokenChanged(auth: Auth, next: NextOrObserver<User | null>): Unsubscribe {
  return auth.onIdTokenChanged(next);
}

export function onUserChanged(auth: Auth, next: NextOrObserver<User | null>): Unsubscribe {
  return auth.onUserChanged(next);
}

export function beforeAuthStateChanged(
  auth: Auth,
  callback: (user: User | null) => void | Promise<void>,
  onAbort?: () => void,
): Unsubscribe {
  return auth.beforeAuthStateChanged(callback, onAbort);
}

export function updateCurrentUser(auth: Auth, user: User | null): Promise<void> {
  return auth.updateCurrentUser(user);
}

export function signOut(auth: Auth): Promise<void> {
  return auth.signOut();
}

export function createUserWithEmailAndPassword(auth: Auth, email: string, password: string): Promise<UserCredential> {
  return auth.createAccount(email, password);
}

export function signInWithEmailAndPassword(auth: Auth, email: string, password: string): Promise<UserCredential> {
  return auth.signIn(EmailAuthProvider.credential(email, password));
}

export function signInAnonymously(auth: Auth): Promise<UserCredential> {
  return auth.signInAnonymous();
}

export async function signInWithCustomToken(auth: Auth, token: string): Promise<UserCredential> {
  return auth.signIn(toAuthCredential({ kind: "custom-token", token }));
}

export async function signInWithCredential(
  auth: Auth,
  credential: AuthCredential | Credential,
): Promise<UserCredential> {
  return auth.signIn(toAuthCredential(credential));
}

export async function signInWithEmailLink(auth: Auth, email: string, emailLink: string): Promise<UserCredential> {
  return auth.signIn(EmailAuthProvider.credentialWithLink(email, emailLink));
}

export function isSignInWithEmailLink(_auth: Auth, emailLink: string): boolean {
  return ActionCodeURL.parseLink(emailLink)?.operation === "EMAIL_SIGNIN";
}

export function signInWithPhoneNumber(
  auth: Auth,
  phoneNumber: string,
  verifier?: ApplicationVerifier,
  forceResend = false,
): Promise<ConfirmationResult> {
  return sendConfirmation(auth, phoneNumber, verifier, forceResend, (credential) => auth.signIn(credential));
}

export function linkWithPhoneNumber(
  user: User,
  phoneNumber: string,
  verifier?: ApplicationVerifier,
): Promise<ConfirmationResult> {
  const auth = authFor(user);
  return sendConfirmation(auth, phoneNumber, verifier, false, (credential) => auth.link(user, credential));
}

export function reauthenticateWithPhoneNumber(
  user: User,
  phoneNumber: string,
  verifier?: ApplicationVerifier,
): Promise<ConfirmationResult> {
  const auth = authFor(user);
  return sendConfirmation(auth, phoneNumber, verifier, false, (credential) => auth.reauthenticate(user, credential));
}

function providerCredential(auth: Auth, provider: AuthProvider): Promise<AuthCredential> {
  return platform.os === "web" ? webProviderCredential(provider, auth) : nativeProviderCredential(auth, provider);
}

export async function signInWithProvider(auth: Auth, provider: AuthProvider): Promise<UserCredential> {
  return auth.signIn(await providerCredential(auth, provider));
}

export async function linkWithProvider(user: User, provider: AuthProvider): Promise<UserCredential> {
  const auth = authFor(user);
  return auth.link(user, await providerCredential(auth, provider));
}

export async function reauthenticateWithProvider(user: User, provider: AuthProvider): Promise<UserCredential> {
  const auth = authFor(user);
  return auth.reauthenticate(user, await providerCredential(auth, provider));
}

export const signInWithPopup = signInWithProvider;
export const signInWithRedirect = signInWithProvider;
export const linkWithPopup = linkWithProvider;
export const linkWithRedirect = linkWithProvider;
export const reauthenticateWithPopup = reauthenticateWithProvider;
export const reauthenticateWithRedirect = reauthenticateWithProvider;

export async function getRedirectResult(_auth: Auth): Promise<UserCredential | null> {
  return null;
}

export async function sendPasswordResetEmail(
  auth: Auth,
  email: string,
  settings?: ActionCodeSettings | null,
): Promise<void> {
  await auth.post("accounts:sendOobCode", { requestType: "PASSWORD_RESET", email, ...settingsBody(settings) });
}

export async function sendSignInLinkToEmail(auth: Auth, email: string, settings: ActionCodeSettings): Promise<void> {
  if (settings.handleCodeInApp !== true) {
    throw authError("invalidArgument", "an email sign-in link needs handleCodeInApp");
  }
  await auth.post("accounts:sendOobCode", { requestType: "EMAIL_SIGNIN", email, ...settingsBody(settings) });
}

export async function confirmPasswordReset(auth: Auth, oobCode: string, newPassword: string): Promise<void> {
  await auth.post("accounts:resetPassword", { oobCode, newPassword });
}

export async function checkActionCode(auth: Auth, oobCode: string): Promise<ActionCodeInfo> {
  return actionCodeInfo(await auth.post("accounts:resetPassword", { oobCode }));
}

export async function verifyPasswordResetCode(auth: Auth, oobCode: string): Promise<string> {
  const email = (await checkActionCode(auth, oobCode)).data.email;
  if (!email) throw authError("invalidResponse", "the reply has no usable email");
  return email;
}

export async function applyActionCode(auth: Auth, oobCode: string): Promise<void> {
  await auth.post("accounts:update", { oobCode });
}

export async function fetchSignInMethodsForEmail(auth: Auth, email: string): Promise<string[]> {
  const reply = await auth.post("accounts:createAuthUri", { identifier: email, continueUri: "http://localhost" });
  const methods = reply.signinMethods;
  return Array.isArray(methods) ? methods.filter((method) => typeof method === "string") : [];
}

export async function revokeToken(auth: Auth, authorizationCode: string): Promise<void> {
  await revoke(auth, "CODE", authorizationCode);
}

export async function revokeAccessToken(auth: Auth, accessToken: string): Promise<void> {
  await revoke(auth, "ACCESS_TOKEN", accessToken);
}

async function revoke(auth: Auth, tokenType: string, token: string): Promise<void> {
  const user = auth.currentUser();
  if (user === null) throw authError("noCurrentUser", "no user is signed in; nothing to revoke");
  await auth.userPost(user, "accounts:revokeToken", { providerId: "apple.com", tokenType, token }, "v2");
}

export async function initializeRecaptchaConfig(auth: Auth): Promise<void> {
  const { siteKey, passwordChecked, passwordEnforced, othersEnforced } = await auth.recaptchaConfig();
  const solvable = siteKey !== null && (await canSolve());
  if (othersEnforced || (passwordEnforced && !solvable)) {
    throw authError("missingRecaptchaToken", "the project enforces reCAPTCHA Enterprise, whose tokens this app cannot make");
  }
  if (solvable && passwordChecked) auth.recaptchaKey = { tenant: auth.tenantId, key: siteKey };
}

export function getMultiFactorResolver(_auth: Auth, error: unknown): MultiFactorResolver {
  const resolver = resolverOf(error);
  if (resolver === null) throw authError("invalidArgument", "that error needs no second factor");
  return resolver;
}

export function getAdditionalUserInfo(result: UserCredential): AdditionalUserInfo | null {
  return result.additionalUserInfo;
}

function authFor(user: User): Auth {
  if (user.auth instanceof Auth) return user.auth;
  throw authError("invalidArgument", "that is not a user of this SDK");
}

export function multiFactor(user: User): MultiFactorUser {
  return new MultiFactorUser(authFor(user), user);
}

export function getIdToken(user: User, forceRefresh = false): Promise<string> {
  return user.getIdToken(forceRefresh);
}

export function getIdTokenResult(user: User, forceRefresh = false): Promise<IdTokenResult> {
  return user.getIdTokenResult(forceRefresh);
}

export function reload(user: User): Promise<void> {
  return user.reload();
}

export function deleteUser(user: User): Promise<void> {
  return user.delete();
}

export async function linkWithCredential(user: User, credential: AuthCredential): Promise<UserCredential> {
  return authFor(user).link(user, credential);
}

export async function reauthenticateWithCredential(user: User, credential: AuthCredential): Promise<UserCredential> {
  return authFor(user).reauthenticate(user, credential);
}

export async function unlink(user: User, providerId: string): Promise<User> {
  if (!user.providerData.some((info) => info.providerId === providerId)) {
    throw authError("noSuchProvider", `the account does not have the provider ${providerId}`);
  }
  await authFor(user).updateAccount(user, { deleteProvider: [providerId] });
  return user;
}

export interface ProfileUpdate {
  displayName?: string | null;
  photoURL?: string | null;
}

export async function updateProfile(user: User, { displayName, photoURL }: ProfileUpdate): Promise<void> {
  if (displayName === undefined && photoURL === undefined) return;
  const changes: Reply = {};
  const deleteAttribute: string[] = [];
  if (displayName) changes.displayName = displayName;
  else if (displayName !== undefined) deleteAttribute.push("DISPLAY_NAME");
  if (photoURL) changes.photoUrl = photoURL;
  else if (photoURL !== undefined) deleteAttribute.push("PHOTO_URL");
  if (deleteAttribute.length > 0) changes.deleteAttribute = deleteAttribute;
  await authFor(user).updateAccount(user, changes);
}

export async function updateEmail(user: User, email: string): Promise<void> {
  await authFor(user).updateAccount(user, { email });
}

export async function updatePassword(user: User, password: string): Promise<void> {
  await authFor(user).updateAccount(user, { password });
}

export async function updatePhoneNumber(user: User, credential: PhoneAuthCredential): Promise<void> {
  await authFor(user).link(user, credential, "update");
}

export async function sendEmailVerification(user: User, settings?: ActionCodeSettings | null): Promise<void> {
  const body = { requestType: "VERIFY_EMAIL", ...settingsBody(settings) };
  await authFor(user).userPost(user, "accounts:sendOobCode", body);
}

export async function verifyBeforeUpdateEmail(
  user: User,
  newEmail: string,
  settings?: ActionCodeSettings | null,
): Promise<void> {
  const body = { requestType: "VERIFY_AND_CHANGE_EMAIL", newEmail, ...settingsBody(settings) };
  await authFor(user).userPost(user, "accounts:sendOobCode", body);
}
