const SDK_VERSION = "13.5.0";
const SDK_BASE = `https://www.gstatic.com/firebasejs/${SDK_VERSION}`;
const PROTOCOL = 2;
const CODED = "nshfb2:";
const DEFAULT_APP = "[DEFAULT]";
const SESSION_LIMIT_MS = 300_000;
const RECAPTCHA_LIMIT_MS = 120_000;
const POLL_MS = 100;
const PUSH_SCOPE = "/firebase-cloud-messaging-push-scope";
const SERVICE_WORKER = "/firebase-messaging-sw.js";

class HostError extends Error {
  constructor(code, message, nativeCode) {
    const details = nativeCode ? { nativeCode } : undefined;
    super(CODED + JSON.stringify({ code, message, details }));
    this.code = code;
  }
}

const fail = (code, message, nativeCode) => new HostError(code, message, nativeCode);

const missing = (message) => () => {
  throw fail("core/unavailable", message);
};

function sdkCode(error) {
  const code = error && typeof error.code === "string" ? error.code : undefined;
  return code && /^[a-z-]+\/[a-z-]+$/.test(code) ? code : undefined;
}

function wrapped(error, code, what) {
  if (error instanceof HostError) return error;
  return fail(code, `${what} failed`, sdkCode(error));
}

function defined(object) {
  return Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined && value !== null));
}

function once(start) {
  let pending = null;
  return () => {
    pending ??= start().catch((error) => {
      pending = null;
      throw error;
    });
    return pending;
  };
}

export function firebaseHost(player, options = {}) {
  const scope = globalThis;
  const configs = new Map();
  const modules = new Map();
  const scripts = new Map();
  let collecting = true;

  if (options.config) configs.set(DEFAULT_APP, options.config);

  const hasDocument = () => typeof scope.document?.createElement === "function";
  const canPush = () =>
    hasDocument() &&
    typeof scope.Notification === "function" &&
    typeof scope.navigator?.serviceWorker?.register === "function" &&
    typeof scope.PushManager === "function";

  function sdk(name) {
    let loading = modules.get(name);
    if (!loading) {
      loading = import(`${SDK_BASE}/firebase-${name}.js`).catch(() => {
        modules.delete(name);
        throw fail("core/unavailable", `firebase-${name} ${SDK_VERSION} did not load; check the page's network and Content-Security-Policy`);
      });
      modules.set(name, loading);
    }
    return loading;
  }

  function script(src) {
    let loading = scripts.get(src);
    if (!loading) {
      loading = new Promise((resolve, reject) => {
        const element = scope.document.createElement("script");
        element.src = src;
        element.async = true;
        element.onload = () => resolve();
        element.onerror = () => {
          element.remove();
          scripts.delete(src);
          reject(fail("core/unavailable", "the reCAPTCHA script did not load"));
        };
        scope.document.head.appendChild(element);
      });
      scripts.set(src, loading);
    }
    return loading;
  }

  let created = null;
  const firebaseApp = once(async () => {
    const config = configs.get(DEFAULT_APP);
    if (!config) throw fail("core/not-configured", "the page host has no Firebase options; call initializeApp first");
    const { getApps, initializeApp } = await sdk("app");
    const existing = getApps().find((app) => app.name === DEFAULT_APP);
    const app =
      existing ??
      initializeApp(
        defined({
          apiKey: config.apiKey,
          appId: config.appId,
          projectId: config.projectId,
          messagingSenderId: config.messagingSenderId,
          storageBucket: config.storageBucket,
          databaseURL: config.databaseURL,
          measurementId: config.measurementId,
          authDomain: config.authDomain,
        }),
      );
    app.automaticDataCollectionEnabled = collecting;
    created = app;
    return app;
  });

  let consent = null;
  const consentNames = {
    adStorage: "ad_storage",
    analyticsStorage: "analytics_storage",
    adUserData: "ad_user_data",
    adPersonalization: "ad_personalization",
  };

  const analytics = once(async () => {
    if (!hasDocument()) throw fail("core/unavailable", "this page cannot run Firebase Analytics");
    const app = await firebaseApp();
    const module = await sdk("analytics");
    if (!(await module.isSupported())) throw fail("core/unavailable", "this browser cannot run Firebase Analytics");
    if (consent) module.setConsent(consent);
    return { module, instance: module.initializeAnalytics(app, options.analytics ?? {}) };
  });

  async function withAnalytics(what, use) {
    const { module, instance } = await analytics();
    try {
      use(module, instance);
    } catch (error) {
      throw wrapped(error, "analytics/invalid-argument", what);
    }
    return {};
  }

  const perf = once(async () => {
    if (!hasDocument()) throw fail("core/unavailable", "this page cannot run Firebase Performance");
    const app = await firebaseApp();
    const module = await sdk("performance");
    try {
      return { module, instance: module.initializePerformance(app, options.performance ?? {}) };
    } catch (error) {
      throw wrapped(error, "perf/sdk-error", "Performance");
    }
  });
  const traces = new Map();
  let traceSerial = 0;

  async function withPerf(what, use) {
    const { module, instance } = await perf();
    try {
      return use(module, instance);
    } catch (error) {
      throw wrapped(error, "perf/sdk-error", what);
    }
  }

  const messagingOptions = options.messaging ?? {};
  const notifications = new Map();

  const messaging = once(async () => {
    if (!canPush()) throw fail("core/unavailable", "this browser has no push messaging");
    const app = await firebaseApp();
    const module = await sdk("messaging");
    if (!(await module.isSupported())) throw fail("core/unavailable", "this browser cannot run Firebase Messaging");
    const instance = module.getMessaging(app);
    module.onMessage(instance, (payload) => player.hostEvent("firebase.messaging.message", remoteMessage(payload)));
    return { module, instance };
  });

  async function registration() {
    if (!canPush()) throw fail("core/unavailable", "this browser has no push messaging");
    const path = messagingOptions.serviceWorker ?? SERVICE_WORKER;
    try {
      return await scope.navigator.serviceWorker.register(path, { scope: messagingOptions.scope ?? PUSH_SCOPE });
    } catch {
      throw fail("messaging/unregistered", "the messaging service worker did not register; serve firebase-messaging-sw.js");
    }
  }

  async function registered() {
    if (!canPush()) return null;
    return (await scope.navigator.serviceWorker.getRegistration(messagingOptions.scope ?? PUSH_SCOPE)) ?? null;
  }

  function permission() {
    const state = canPush() ? scope.Notification.permission : "denied";
    const status = { granted: "authorized", denied: "denied" }[state] ?? "notDetermined";
    return { permission: state, status };
  }

  function remoteMessage(payload) {
    const notification = payload.notification
      ? defined({ title: payload.notification.title, body: payload.notification.body })
      : null;
    const fcmOptions = defined({
      link: payload.fcmOptions?.link,
      analyticsLabel: payload.fcmOptions?.analyticsLabel,
      imageUrl: payload.notification?.image,
    });
    return defined({
      messageId: payload.messageId,
      data: payload.data ?? {},
      notification,
      from: payload.from,
      collapseKey: payload.collapseKey,
      fcmOptions: Object.keys(fcmOptions).length > 0 ? fcmOptions : undefined,
    });
  }

  let session = null;

  function returned(href, callback) {
    const origin = scope.location?.origin;
    if (!origin || typeof href !== "string" || !href.startsWith(origin + "/")) return false;
    return callback.includes("://") ? href.startsWith(callback) : true;
  }

  function openSession({ url, callbackScheme }) {
    if (typeof scope.open !== "function") throw fail("core/unavailable", "this page cannot open a sign-in window");
    session?.cancel();
    const width = 500;
    const height = 640;
    const left = Math.max(0, ((scope.screen?.width ?? width) - width) / 2);
    const top = Math.max(0, ((scope.screen?.height ?? height) - height) / 2);
    const popup = scope.open(url, "nsh-firebase-session", `popup=yes,width=${width},height=${height},left=${left},top=${top}`);
    if (!popup) throw fail("auth/popup-blocked", "the browser blocked the sign-in window");
    return new Promise((resolve, reject) => {
      const current = {};
      const finish = (error, reply) => {
        clearInterval(poll);
        clearTimeout(limit);
        if (session === current) session = null;
        try {
          popup.close();
        } catch {}
        if (error) reject(error);
        else resolve(reply);
      };
      current.cancel = () => finish(fail("core/cancelled", "a new sign-in window replaced this one"));
      session = current;
      const poll = setInterval(() => {
        let href;
        try {
          href = popup.location.href;
        } catch {}
        if (returned(href, callbackScheme)) return finish(null, { url: href });
        if (popup.closed) finish(fail("core/cancelled", "the sign-in window was closed"));
      }, POLL_MS);
      const limit = setTimeout(() => finish(fail("core/timeout", "the sign-in window got no answer")), SESSION_LIMIT_MS);
    });
  }

  async function recaptcha({ siteKey, action, enterprise }) {
    if (!hasDocument()) throw fail("core/unavailable", "this page cannot show reCAPTCHA");
    const key = encodeURIComponent(siteKey);
    const deadline = (work) =>
      new Promise((resolve, reject) => {
        const limit = setTimeout(() => reject(fail("core/timeout", "reCAPTCHA gave no token")), RECAPTCHA_LIMIT_MS);
        work.then(
          (token) => {
            clearTimeout(limit);
            if (typeof token === "string" && token !== "") resolve({ token });
            else reject(fail("auth/captcha-check-failed", "reCAPTCHA gave an empty token"));
          },
          (error) => {
            clearTimeout(limit);
            reject(wrapped(error, "auth/captcha-check-failed", "reCAPTCHA"));
          },
        );
      });
    if (enterprise) {
      await script(`https://www.google.com/recaptcha/enterprise.js?render=${key}`);
      const api = scope.grecaptcha.enterprise;
      return deadline(new Promise((resolve) => api.ready(resolve)).then(() => api.execute(siteKey, { action: action ?? "verify" })));
    }
    if (action) {
      await script(`https://www.google.com/recaptcha/api.js?render=${key}`);
      const api = scope.grecaptcha;
      return deadline(new Promise((resolve) => api.ready(resolve)).then(() => api.execute(siteKey, { action })));
    }
    await script("https://www.google.com/recaptcha/api.js?render=explicit");
    const api = scope.grecaptcha;
    const holder = scope.document.createElement("div");
    holder.style.display = "none";
    scope.document.body.appendChild(holder);
    const solved = new Promise((resolve, reject) =>
      api.ready(() => {
        const widget = api.render(holder, {
          sitekey: siteKey,
          size: "invisible",
          callback: resolve,
          "error-callback": () => reject(fail("auth/captcha-check-failed", "reCAPTCHA failed")),
          "expired-callback": () => reject(fail("auth/captcha-check-failed", "the reCAPTCHA answer expired")),
        });
        api.execute(widget);
      }),
    );
    return deadline(solved).finally(() => holder.remove());
  }

  const functions = new Map([
    [
      "firebase.core.capabilities",
      () => {
        const products = hasDocument() ? ["analytics", "perf"] : [];
        if (canPush()) products.push("messaging");
        const features = [];
        if (typeof scope.open === "function") features.push("session");
        if (hasDocument()) features.push("recaptcha");
        return {
          protocol: PROTOCOL,
          platform: "web",
          sdkVersion: SDK_VERSION,
          products,
          features,
          configured: configs.has(DEFAULT_APP),
        };
      },
    ],
    [
      "firebase.core.configure",
      ({ app, options: config }) => {
        if (!config) throw fail("core/not-configured", "configure needs the app's Firebase options");
        const name = app ?? DEFAULT_APP;
        const known = configs.get(name);
        if (known && (known.apiKey !== config.apiKey || known.appId !== config.appId || known.projectId !== config.projectId)) {
          throw fail("core/config-mismatch", "the page host already holds other options for this app");
        }
        configs.set(name, config);
        return { configured: true };
      },
    ],
    [
      "firebase.core.setAutomaticDataCollectionEnabled",
      ({ enabled }) => {
        collecting = enabled;
        if (created) created.automaticDataCollectionEnabled = enabled;
        return {};
      },
    ],
    ["firebase.analytics.logEvent", ({ name, params }) => withAnalytics(name, (m, a) => m.logEvent(a, name, params ?? undefined))],
    ["firebase.analytics.setUserId", ({ userId }) => withAnalytics("setUserId", (m, a) => m.setUserId(a, userId))],
    ["firebase.analytics.appInstanceId", missing("the Firebase JS SDK gives no app instance id")],
    ["firebase.analytics.sessionId", missing("the Firebase JS SDK gives no session id")],
    ["firebase.analytics.resetData", missing("the Firebase JS SDK cannot reset analytics data")],
    ["firebase.analytics.setSessionTimeout", missing("the Firebase JS SDK has no session timeout setting")],
    ["firebase.analytics.logTransaction", missing("StoreKit transactions are logged on iOS only")],
    ["firebase.analytics.initiateOnDeviceConversion", missing("on-device conversion is measured on iOS only")],
    [
      "firebase.analytics.getGoogleAnalyticsClientId",
      async () => {
        const { module, instance } = await analytics();
        try {
          return { clientId: await module.getGoogleAnalyticsClientId(instance) };
        } catch (error) {
          throw wrapped(error, "analytics/invalid-argument", "getGoogleAnalyticsClientId");
        }
      },
    ],
    [
      "firebase.analytics.setUserProperty",
      ({ name, value }) => withAnalytics("setUserProperty", (m, a) => m.setUserProperties(a, { [name]: value })),
    ],
    [
      "firebase.analytics.logScreenView",
      ({ screenName, screenClass, params }) =>
        withAnalytics("screen_view", (m, a) =>
          m.logEvent(a, "screen_view", defined({ firebase_screen: screenName, firebase_screen_class: screenClass, ...params })),
        ),
    ],
    [
      "firebase.analytics.setConsent",
      async (args) => {
        const settings = {};
        for (const [name, key] of Object.entries(consentNames)) if (args[name]) settings[key] = args[name];
        consent = { ...consent, ...settings };
        if (modules.has("analytics")) (await sdk("analytics")).setConsent(settings);
        return {};
      },
    ],
    [
      "firebase.analytics.setCollectionEnabled",
      ({ enabled }) => withAnalytics("setCollectionEnabled", (m, a) => m.setAnalyticsCollectionEnabled(a, enabled)),
    ],
    [
      "firebase.analytics.setDefaultEventParameters",
      ({ params }) => withAnalytics("setDefaultEventParameters", (m) => m.setDefaultEventParameters(params ?? {})),
    ],
    [
      "firebase.perf.startTrace",
      ({ name }) =>
        withPerf(name, (m, p) => {
          const trace = m.trace(p, name);
          trace.start();
          traceSerial += 1;
          const id = `trace-${traceSerial}`;
          traces.set(id, trace);
          return { id };
        }),
    ],
    [
      "firebase.perf.stopTrace",
      ({ id, metrics, attributes }) =>
        withPerf("stopTrace", () => {
          const trace = traces.get(id);
          if (!trace) throw fail("perf/sdk-error", "no running trace has that id");
          traces.delete(id);
          for (const [name, value] of Object.entries(metrics ?? {})) trace.putMetric(name, value);
          for (const [name, value] of Object.entries(attributes ?? {})) trace.putAttribute(name, value);
          trace.stop();
          return {};
        }),
    ],
    [
      "firebase.perf.setCollectionEnabled",
      ({ enabled }) =>
        withPerf("setCollectionEnabled", (_, p) => {
          p.dataCollectionEnabled = enabled;
          return {};
        }),
    ],
    ["firebase.perf.isCollectionEnabled", () => withPerf("isCollectionEnabled", (_, p) => ({ enabled: p.dataCollectionEnabled }))],
    [
      "firebase.perf.setInstrumentationEnabled",
      ({ enabled }) =>
        withPerf("setInstrumentationEnabled", (_, p) => {
          p.instrumentationEnabled = enabled;
          return {};
        }),
    ],
    [
      "firebase.messaging.token",
      async () => {
        if (permission().permission === "denied") throw fail("messaging/permission-blocked", "notifications are blocked");
        const { module, instance } = await messaging();
        const serviceWorkerRegistration = await registration();
        try {
          const token = await module.getToken(instance, defined({ vapidKey: messagingOptions.vapidKey, serviceWorkerRegistration }));
          if (!token) throw fail("messaging/token-failed", "Firebase Messaging gave no token");
          return { token };
        } catch (error) {
          throw wrapped(error, "messaging/token-failed", "getToken");
        }
      },
    ],
    [
      "firebase.messaging.deleteToken",
      async () => {
        const { module, instance } = await messaging();
        try {
          await module.deleteToken(instance);
        } catch (error) {
          throw wrapped(error, "messaging/token-failed", "deleteToken");
        }
        return {};
      },
    ],
    ["firebase.messaging.permission", () => permission()],
    [
      "firebase.messaging.requestPermission",
      async () => {
        if (!canPush()) return permission();
        await scope.Notification.requestPermission();
        return permission();
      },
    ],
    ["firebase.messaging.registerForRemoteMessages", async () => (await registration(), {})],
    ["firebase.messaging.register", async () => (await registration(), {})],
    ["firebase.messaging.unregisterForRemoteMessages", async () => (await (await registered())?.unregister(), {})],
    ["firebase.messaging.unregister", async () => (await (await registered())?.unregister(), {})],
    ["firebase.messaging.isRegisteredForRemoteMessages", async () => ({ registered: (await registered()) !== null })],
    ["firebase.messaging.initialMessage", () => ({ message: null })],
    [
      "firebase.messaging.setForegroundPresentation",
      missing("the browser shows no notification for a message while the page is in front"),
    ],
    [
      "firebase.messaging.subscribe",
      () => {
        throw fail("core/unavailable", "topics on the web are subscribed by your server with the token");
      },
    ],
    [
      "firebase.messaging.unsubscribe",
      () => {
        throw fail("core/unavailable", "topics on the web are unsubscribed by your server with the token");
      },
    ],
    ["firebase.messaging.isAutoInitEnabled", () => ({ enabled: true })],
    ["firebase.messaging.setAutoInitEnabled", missing("the Firebase JS SDK has no auto-init setting")],
    [
      "firebase.messaging.setDeliveryMetricsExport",
      missing("on the web, delivery metrics are exported from the messaging service worker"),
    ],
    ["firebase.messaging.isDeliveryMetricsExport", () => ({ enabled: false })],
    [
      "firebase.messaging.show",
      ({ id, title, body, silent }) => {
        if (permission().permission !== "granted") return { shown: false };
        notifications.get(id)?.close();
        const shown = new scope.Notification(title, defined({ body, tag: id, silent }));
        shown.onclose = () => notifications.get(id) === shown && notifications.delete(id);
        notifications.set(id, shown);
        return { shown: true };
      },
    ],
    [
      "firebase.messaging.close",
      ({ id }) => {
        notifications.get(id)?.close();
        notifications.delete(id);
        return {};
      },
    ],
    [
      "firebase.messaging.setBadge",
      async ({ count }) => {
        const navigator = scope.navigator;
        if (typeof navigator?.setAppBadge !== "function") return { applied: false };
        try {
          if (count > 0) await navigator.setAppBadge(count);
          else await navigator.clearAppBadge();
          return { applied: true };
        } catch {
          return { applied: false };
        }
      },
    ],
    ["firebase.auth.openSession", openSession],
    ["firebase.auth.recaptcha", recaptcha],
  ]);

  return {
    names: () => [...functions.keys()],
    handles: (name) => functions.has(name),
    async call(name, args) {
      const handler = functions.get(name);
      if (!handler) throw fail("core/host-error", `the page host handles no ${name}`);
      return handler(args ?? {});
    },
  };
}

export function createHost(player) {
  return firebaseHost(player);
}
