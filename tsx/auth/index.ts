export { SDK_VERSION } from "../core";
export {
  type ActionCodeInfo,
  type ActionCodeOperationName,
  type ActionCodeSettings,
  ActionCodeURL,
  parseActionCodeURL,
} from "./action";
export {
  type AdditionalUserInfo,
  Auth,
  type EmulatorConfig,
  type NextFn,
  type NextOrObserver,
  REFRESH_MARGIN_MS,
  type Unsubscribe,
  type UserCredential,
} from "./auth";
export {
  ActionCodeOperation,
  FactorId,
  type OperationName,
  OperationType,
  PhoneAuthState,
  ProviderId,
  SignInMethod,
} from "./constants";
export {
  type AppleFullPersonName,
  AuthCredential,
  EmailAuthCredential,
  GameCenterAuthCredential,
  type GameCenterSignature,
  OAuthCredential,
  type OAuthCredentialOptions,
  PhoneAuthCredential,
} from "./credentials";
export { AUTH_CODES, AuthError, type AuthErrorData, isSessionLost } from "./error";
export {
  type MultiFactorAssertion,
  type MultiFactorInfo,
  MultiFactorResolver,
  MultiFactorSession,
  MultiFactorUser,
  PhoneMultiFactorGenerator,
  type PhoneMultiFactorInfo,
  TotpMultiFactorGenerator,
  type TotpMultiFactorInfo,
  TotpSecret,
} from "./mfa";
export * from "./modular";
export {
  appleSignIn,
  gameCenterSignIn,
  googleSignIn,
  openSession,
  playGamesSignIn,
  providerSignIn,
  SecureStore,
  verifyPhone,
} from "./native";
export {
  type ApplicationVerifier,
  type ConfirmationResult,
  PhoneAuthListener,
  PhoneAuthProvider,
  type PhoneAuthSnapshot,
  type PhoneInfoOptions,
  verifyPhoneNumber,
  verifyPhoneNumberForMultiFactor,
  verifyPhoneNumberWithMultiFactorInfo,
} from "./phone";
export { type PasswordPolicy, type PasswordValidationStatus, validatePassword } from "./policy";
export {
  AppleAuthProvider,
  type AuthProvider,
  type CustomParameters,
  EmailAuthProvider,
  FacebookAuthProvider,
  FederatedAuthProvider,
  GameCenterAuthProvider,
  GithubAuthProvider,
  GoogleAuthProvider,
  MicrosoftAuthProvider,
  OAuthProvider,
  OIDCAuthProvider,
  PlayGamesAuthProvider,
  SAMLAuthProvider,
  TwitterAuthProvider,
  YahooAuthProvider,
} from "./providers";
export { type RecaptchaChallenge, type RecaptchaOptions, RecaptchaVerifier, RecaptchaView } from "./recaptcha";
export { AuthSettings } from "./settings";
export {
  inMemoryPersistence,
  type KeyValueStore,
  localPersistence,
  MemoryStore,
  type Persistence,
  sessionPersistence,
  StorageStore,
  storeKey,
} from "./store";
export {
  type AuthUser,
  type Credential,
  type IdTokenResult,
  type ParsedToken,
  User,
  type UserInfo,
  type UserMetadata,
  type UserProfile,
} from "./user";
export { recaptcha } from "./web";
export { formEncode, identityUrl, refreshUrl, uidFromIdToken } from "./wire";
