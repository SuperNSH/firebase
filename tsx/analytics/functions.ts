import { CODES, FirebaseError, nativeCall } from "../core";
import { type Analytics, handled, type OnDeviceConversionKind } from "./native";
import type { Consent, EventParams, UserPropertyValue } from "./types";
import { validateUserProperty } from "./validate";

export interface ScreenViewParams extends EventParams {
  screen_name?: string;
  screen_class?: string;
}

const E164 = /^\+[1-9]\d{0,14}$/;

function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

export function logEvent(analytics: Analytics, name: string, params?: EventParams): Promise<void> {
  return analytics.logEvent(name, params);
}

export function logScreenView(analytics: Analytics, params: ScreenViewParams): Promise<void> {
  const { screen_name, screen_class, ...others } = params;
  if (typeof screen_name !== "string") throw invalid("logScreenView needs a screen_name");
  return analytics.logScreenView(screen_name, screen_class, Object.keys(others).length > 0 ? others : undefined);
}

export function setUserId(analytics: Analytics, userId: string | null): Promise<void> {
  return analytics.setUserId(userId);
}

export function setUserProperty(
  analytics: Analytics,
  name: string,
  value: UserPropertyValue | null,
): Promise<void> {
  return analytics.setUserProperty(name, value);
}

export function setUserProperties(
  analytics: Analytics,
  properties: Record<string, UserPropertyValue | null>,
): Promise<void> {
  const entries = Object.entries(properties);
  for (const [name, value] of entries) validateUserProperty(name, value);
  return handled(Promise.all(entries.map(([name, value]) => analytics.setUserProperty(name, value))).then(() => {}));
}

export function setConsent(analytics: Analytics, consent: Consent): Promise<void> {
  return analytics.setConsent(consent);
}

export function setAnalyticsCollectionEnabled(analytics: Analytics, enabled: boolean): Promise<void> {
  return analytics.setAnalyticsCollectionEnabled(enabled);
}

export function setSessionTimeoutDuration(analytics: Analytics, milliseconds = 1_800_000): Promise<void> {
  return analytics.setSessionTimeoutDuration(milliseconds);
}

export function resetAnalyticsData(analytics: Analytics): Promise<void> {
  return analytics.resetAnalyticsData();
}

export function setDefaultEventParameters(analytics: Analytics, params: EventParams | null): Promise<void> {
  return analytics.setDefaultEventParameters(params);
}

export function getAppInstanceId(analytics: Analytics): Promise<string | null> {
  return analytics.getAppInstanceId();
}

export function getSessionId(analytics: Analytics): Promise<number | null> {
  return analytics.getSessionId();
}

export function getGoogleAnalyticsClientId(analytics: Analytics): Promise<string> {
  return analytics.getGoogleAnalyticsClientId();
}

export function logTransaction(_analytics: Analytics, transactionId: string): Promise<void> {
  return handled(nativeCall("firebase.analytics.logTransaction", { transactionId }).then(() => {}));
}

function convert(kind: OnDeviceConversionKind, value: string): Promise<void> {
  if (typeof value !== "string" || value === "") throw invalid("on-device conversion needs a value");
  return handled(nativeCall("firebase.analytics.initiateOnDeviceConversion", { kind, value }).then(() => {}));
}

export function initiateOnDeviceConversionMeasurementWithEmailAddress(
  _analytics: Analytics,
  emailAddress: string,
): Promise<void> {
  return convert("email", emailAddress);
}

export function initiateOnDeviceConversionMeasurementWithHashedEmailAddress(
  _analytics: Analytics,
  hashedEmailAddress: string,
): Promise<void> {
  return convert("hashedEmail", hashedEmailAddress);
}

export function initiateOnDeviceConversionMeasurementWithPhoneNumber(
  _analytics: Analytics,
  phoneNumber: string,
): Promise<void> {
  if (!E164.test(phoneNumber)) throw invalid("the phone number must be in E.164 format");
  return convert("phone", phoneNumber);
}

export function initiateOnDeviceConversionMeasurementWithHashedPhoneNumber(
  _analytics: Analytics,
  hashedPhoneNumber: string,
): Promise<void> {
  if (E164.test(hashedPhoneNumber)) throw invalid("the phone number must be hashed");
  return convert("hashedPhone", hashedPhoneNumber);
}
