import {
  getAnalytics,
  getAppInstanceId,
  getGoogleAnalyticsClientId,
  getSessionId,
  initiateOnDeviceConversionMeasurementWithEmailAddress,
  logEvent,
  logScreenView,
  logTransaction,
  resetAnalyticsData,
  setAnalyticsCollectionEnabled,
  setConsent,
  setDefaultEventParameters,
  setSessionTimeoutDuration,
  setUserId,
  setUserProperties,
  setUserProperty,
} from "nsh-firebase/analytics";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { mountContract } from "./runner.app";

const analytics = getAnalytics(initializeApp(demoOptions()));
const params = { title: "one", count: 2 };

mountContract([
  { name: "firebase.analytics.logEvent", run: () => logEvent(analytics, "sample", params) },
  {
    name: "firebase.analytics.logScreenView",
    run: () => logScreenView(analytics, { screen_name: "screenName", screen_class: "screenClass", ...params }),
  },
  { name: "firebase.analytics.setUserId", run: () => setUserId(analytics, "userId") },
  { name: "firebase.analytics.setUserId", vector: 1, run: () => setUserId(analytics, null) },
  { name: "firebase.analytics.setUserProperty", run: () => setUserProperty(analytics, "sample", "hello") },
  { name: "firebase.analytics.setUserProperty", run: () => setUserProperties(analytics, { sample: "hello" }) },
  {
    name: "firebase.analytics.setUserProperty",
    vector: 1,
    run: () => setUserProperty(analytics, "sample", null),
  },
  {
    name: "firebase.analytics.setConsent",
    run: () =>
      setConsent(analytics, {
        adStorage: "granted",
        analyticsStorage: "granted",
        adUserData: "granted",
        adPersonalization: "granted",
      }),
  },
  { name: "firebase.analytics.setCollectionEnabled", run: () => setAnalyticsCollectionEnabled(analytics, true) },
  {
    name: "firebase.analytics.setSessionTimeout",
    run: () => setSessionTimeoutDuration(analytics, 1767258000000),
  },
  { name: "firebase.analytics.resetData", run: () => resetAnalyticsData(analytics) },
  { name: "firebase.analytics.setDefaultEventParameters", run: () => setDefaultEventParameters(analytics, params) },
  {
    name: "firebase.analytics.setDefaultEventParameters",
    vector: 1,
    run: () => setDefaultEventParameters(analytics, null),
  },
  { name: "firebase.analytics.appInstanceId", run: () => getAppInstanceId(analytics) },
  { name: "firebase.analytics.sessionId", run: () => getSessionId(analytics) },
  { name: "firebase.analytics.getGoogleAnalyticsClientId", run: () => getGoogleAnalyticsClientId(analytics) },
  { name: "firebase.analytics.logTransaction", run: () => logTransaction(analytics, "transactionId") },
  {
    name: "firebase.analytics.initiateOnDeviceConversion",
    run: () => initiateOnDeviceConversionMeasurementWithEmailAddress(analytics, "hello"),
  },
]);
