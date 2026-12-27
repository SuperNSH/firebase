import { CODES, FirebaseError, type FirebaseTier, nativeCall } from "../core";
import type { Consent, EventParams, UserPropertyValue } from "./types";
import { validateEventName, validateParams, validateUserProperty } from "./validate";

export type OnDeviceConversionKind = "email" | "phone" | "hashedEmail" | "hashedPhone";

export interface Analytics {
  logEvent(name: string, params?: EventParams): Promise<void>;
  logScreenView(screenName: string, screenClass?: string, params?: EventParams): Promise<void>;
  setUserProperty(key: string, value: UserPropertyValue | null): Promise<void>;
  setUserId(userId: string | null): Promise<void>;
  setConsent(consent: Consent): Promise<void>;
  setDebugViewEnabled(enabled: boolean): Promise<void>;
  setAnalyticsCollectionEnabled(enabled: boolean): Promise<void>;
  setSessionTimeoutDuration(milliseconds: number): Promise<void>;
  resetAnalyticsData(): Promise<void>;
  setDefaultEventParameters(params: EventParams | null): Promise<void>;
  getAppInstanceId(): Promise<string | null>;
  getSessionId(): Promise<number | null>;
  getGoogleAnalyticsClientId(): Promise<string>;
}

export function handled<T>(promise: Promise<T>): Promise<T> {
  // why: callers fire and forget these, and NSH logs every rejection nobody handles.
  promise.catch(() => {});
  return promise;
}

export function unavailable<T>(message: string): Promise<T> {
  return handled(
    Promise.reject(new FirebaseError(CODES.unavailable, message, "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM")),
  );
}

export function validateTimeout(milliseconds: number): void {
  if (Number.isFinite(milliseconds) && milliseconds >= 0) return;
  throw new FirebaseError(CODES.invalidArgument, "the session timeout is a number of milliseconds, 0 or more");
}

const done = (call: Promise<unknown>): Promise<void> => handled(call.then(() => {}));

export class NativeAnalytics implements Analytics {
  constructor(_tier?: FirebaseTier) {}

  logEvent(name: string, params?: EventParams): Promise<void> {
    validateEventName(name);
    return this.logReservedEvent(name, params);
  }

  logReservedEvent(name: string, params: EventParams = {}): Promise<void> {
    validateParams(params);
    return done(nativeCall("firebase.analytics.logEvent", { name, params }));
  }

  logScreenView(screenName: string, screenClass?: string, params?: EventParams): Promise<void> {
    validateParams(params);
    return done(
      nativeCall("firebase.analytics.logScreenView", {
        screenName,
        ...(screenClass === undefined ? {} : { screenClass }),
        ...(params === undefined ? {} : { params }),
      }),
    );
  }

  setUserProperty(key: string, value: UserPropertyValue | null): Promise<void> {
    validateUserProperty(key, value);
    return done(
      nativeCall("firebase.analytics.setUserProperty", {
        name: key,
        value: value === null ? null : String(value),
      }),
    );
  }

  setUserId(userId: string | null): Promise<void> {
    return done(nativeCall("firebase.analytics.setUserId", { userId }));
  }

  setConsent(consent: Consent): Promise<void> {
    const { adStorage, analyticsStorage, adUserData, adPersonalization } = consent;
    return done(
      nativeCall("firebase.analytics.setConsent", {
        analyticsStorage,
        ...(adStorage === undefined ? {} : { adStorage }),
        ...(adUserData === undefined ? {} : { adUserData }),
        ...(adPersonalization === undefined ? {} : { adPersonalization }),
      }),
    );
  }

  setDebugViewEnabled(_enabled: boolean): Promise<void> {
    return unavailable("the Firebase SDK turns DebugView on from a launch argument");
  }

  setAnalyticsCollectionEnabled(enabled: boolean): Promise<void> {
    return done(nativeCall("firebase.analytics.setCollectionEnabled", { enabled }));
  }

  setSessionTimeoutDuration(milliseconds: number): Promise<void> {
    validateTimeout(milliseconds);
    return done(nativeCall("firebase.analytics.setSessionTimeout", { ms: Math.round(milliseconds) }));
  }

  resetAnalyticsData(): Promise<void> {
    return done(nativeCall("firebase.analytics.resetData", {}));
  }

  setDefaultEventParameters(params: EventParams | null): Promise<void> {
    validateParams(params ?? undefined);
    return done(nativeCall("firebase.analytics.setDefaultEventParameters", { params }));
  }

  getAppInstanceId(): Promise<string | null> {
    return handled(nativeCall("firebase.analytics.appInstanceId", {}).then((reply) => reply.id ?? null));
  }

  getSessionId(): Promise<number | null> {
    return handled(
      nativeCall("firebase.analytics.sessionId", {}).then((reply) => {
        const id = Number.parseInt(reply.id ?? "", 10);
        return Number.isNaN(id) ? null : id;
      }),
    );
  }

  getGoogleAnalyticsClientId(): Promise<string> {
    return handled(nativeCall("firebase.analytics.getGoogleAnalyticsClientId", {}).then((reply) => reply.clientId));
  }
}
