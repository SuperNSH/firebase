import { interactive, type Probe } from "./call";

export const analytics: Probe<"analytics"> = {
  "firebase.analytics.logEvent": { name: "probe", params: { count: 1 } },
  "firebase.analytics.setUserId": { userId: null },
  "firebase.analytics.setUserProperty": { name: "probe", value: null },
  "firebase.analytics.logScreenView": { screenName: "Probe" },
  "firebase.analytics.setConsent": { adStorage: "denied" },
  "firebase.analytics.setCollectionEnabled": { enabled: true },
  "firebase.analytics.setSessionTimeout": { ms: 60000 },
  "firebase.analytics.resetData": interactive,
  "firebase.analytics.setDefaultEventParameters": { params: null },
  "firebase.analytics.appInstanceId": {},
  "firebase.analytics.sessionId": {},
  "firebase.analytics.getGoogleAnalyticsClientId": {},
  "firebase.analytics.logTransaction": { transactionId: "0" },
  "firebase.analytics.initiateOnDeviceConversion": { kind: "email", value: "probe@example.com" },
};
