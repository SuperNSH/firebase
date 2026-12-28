package dev.nsh.firebase;

import android.content.Context;

import dev.nsh.firebase.analytics.AnalyticsHandlers;
import dev.nsh.firebase.appcheck.AppCheckHandlers;
import dev.nsh.firebase.appdistribution.AppDistributionHandlers;
import dev.nsh.firebase.auth.AuthHandlers;
import dev.nsh.firebase.crashlytics.CrashlyticsHandlers;
import dev.nsh.firebase.inappmessaging.InAppMessagingHandlers;
import dev.nsh.firebase.installations.InstallationsHandlers;
import dev.nsh.firebase.messaging.MessagingHandlers;
import dev.nsh.firebase.perf.PerfHandlers;
import dev.nsh.firebase.pnv.PhoneNumberVerificationHandlers;
import dev.nsh.firebase.remoteconfig.RemoteConfigHandlers;
import dev.nsh.firebase.storage.StorageHandlers;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

public final class NshFirebaseHandlers {
    private static final class Entry {
        final NshFirebaseHandler handler;
        final boolean needsApp;

        Entry(NshFirebaseHandler handler, boolean needsApp) {
            this.handler = handler;
            this.needsApp = needsApp;
        }
    }

    private static final Map<String, Entry> ENTRIES = new LinkedHashMap<>();
    private static final Map<String, String> SDK_CLASSES = new LinkedHashMap<>();

    static {
        SDK_CLASSES.put("core", "com.google.firebase.FirebaseApp");
        SDK_CLASSES.put("installations", "com.google.firebase.installations.FirebaseInstallations");
        SDK_CLASSES.put("analytics", "com.google.firebase.analytics.FirebaseAnalytics");
        SDK_CLASSES.put("crashlytics", "com.google.firebase.crashlytics.FirebaseCrashlytics");
        SDK_CLASSES.put("messaging", "com.google.firebase.messaging.FirebaseMessaging");
        SDK_CLASSES.put("perf", "com.google.firebase.perf.FirebasePerformance");
        SDK_CLASSES.put("remote-config", "com.google.firebase.remoteconfig.FirebaseRemoteConfig");
        SDK_CLASSES.put("appCheck", "com.google.firebase.appcheck.FirebaseAppCheck");
        SDK_CLASSES.put("inAppMessaging", "com.google.firebase.inappmessaging.FirebaseInAppMessaging");
        SDK_CLASSES.put("appDistribution", "com.google.firebase.appdistribution.FirebaseAppDistribution");
        SDK_CLASSES.put("phoneNumberVerification", "com.google.firebase.pnv.FirebasePhoneNumberVerification");

        anytime(Wire.CORE_CAPABILITIES, NshFirebaseCore::capabilities);
        anytime(Wire.CORE_CONFIGURE, NshFirebaseCore::configure);
        configured(Wire.CORE_SET_AUTOMATIC_DATA_COLLECTION_ENABLED, NshFirebaseCore::setAutomaticDataCollectionEnabled);
        anytime(Wire.CORE_PLAY_SERVICES, NshFirebaseCore::playServices);
        anytime(Wire.CORE_MAKE_PLAY_SERVICES_AVAILABLE, NshFirebaseCore::makePlayServicesAvailable);
        anytime(Wire.CORE_IS_RUNNING_IN_TEST_LAB, NshFirebaseCore::isRunningInTestLab);

        // why: a method reference verifies its class at registration, which loads compileOnly SDK classes.
        anytime(Wire.MESSAGING_CREATE_CHANNEL,
                (context, args, reply) -> MessagingHandlers.createChannel(context, args, reply));
        configured(Wire.MESSAGING_TOKEN, (context, args, reply) -> MessagingHandlers.token(context, args, reply));
        configured(Wire.MESSAGING_DELETE_TOKEN,
                (context, args, reply) -> MessagingHandlers.deleteToken(context, args, reply));
        anytime(Wire.MESSAGING_PERMISSION,
                (context, args, reply) -> MessagingHandlers.permission(context, args, reply));
        anytime(Wire.MESSAGING_REQUEST_PERMISSION,
                (context, args, reply) -> MessagingHandlers.requestPermission(context, args, reply));
        anytime(Wire.MESSAGING_REGISTER_FOR_REMOTE_MESSAGES,
                (context, args, reply) -> MessagingHandlers.nothingToDo(context, args, reply));
        anytime(Wire.MESSAGING_UNREGISTER_FOR_REMOTE_MESSAGES,
                (context, args, reply) -> MessagingHandlers.nothingToDo(context, args, reply));
        anytime(Wire.MESSAGING_IS_REGISTERED_FOR_REMOTE_MESSAGES,
                (context, args, reply) -> MessagingHandlers.isRegisteredForRemoteMessages(context, args, reply));
        anytime(Wire.MESSAGING_INITIAL_MESSAGE,
                (context, args, reply) -> MessagingHandlers.initialMessage(context, args, reply));
        anytime(Wire.MESSAGING_SET_FOREGROUND_PRESENTATION,
                (context, args, reply) -> MessagingHandlers.setForegroundPresentation(context, args, reply));
        configured(Wire.MESSAGING_SUBSCRIBE,
                (context, args, reply) -> MessagingHandlers.subscribe(context, args, reply));
        configured(Wire.MESSAGING_UNSUBSCRIBE,
                (context, args, reply) -> MessagingHandlers.unsubscribe(context, args, reply));
        configured(Wire.MESSAGING_IS_AUTO_INIT_ENABLED,
                (context, args, reply) -> MessagingHandlers.isAutoInitEnabled(context, args, reply));
        configured(Wire.MESSAGING_SET_AUTO_INIT_ENABLED,
                (context, args, reply) -> MessagingHandlers.setAutoInitEnabled(context, args, reply));
        configured(Wire.MESSAGING_REGISTER, (context, args, reply) -> MessagingHandlers.register(context, args, reply));
        configured(Wire.MESSAGING_UNREGISTER,
                (context, args, reply) -> MessagingHandlers.unregister(context, args, reply));
        configured(Wire.MESSAGING_SET_DELIVERY_METRICS_EXPORT,
                (context, args, reply) -> MessagingHandlers.setDeliveryMetricsExport(context, args, reply));
        configured(Wire.MESSAGING_IS_DELIVERY_METRICS_EXPORT,
                (context, args, reply) -> MessagingHandlers.isDeliveryMetricsExport(context, args, reply));
        configured(Wire.MESSAGING_SET_NOTIFICATION_DELEGATION,
                (context, args, reply) -> MessagingHandlers.setNotificationDelegation(context, args, reply));
        configured(Wire.MESSAGING_IS_NOTIFICATION_DELEGATION,
                (context, args, reply) -> MessagingHandlers.isNotificationDelegation(context, args, reply));
        anytime(Wire.MESSAGING_BACKGROUND_DONE,
                (context, args, reply) -> MessagingHandlers.backgroundDone(context, args, reply));
        anytime(Wire.MESSAGING_SHOW, (context, args, reply) -> MessagingHandlers.show(context, args, reply));
        anytime(Wire.MESSAGING_CLOSE, (context, args, reply) -> MessagingHandlers.close(context, args, reply));
        anytime(Wire.MESSAGING_SET_BADGE, (context, args, reply) -> MessagingHandlers.setBadge(context, args, reply));

        configured(Wire.ANALYTICS_LOG_EVENT,
                (context, args, reply) -> AnalyticsHandlers.logEvent(context, args, reply));
        configured(Wire.ANALYTICS_SET_USER_ID,
                (context, args, reply) -> AnalyticsHandlers.setUserId(context, args, reply));
        configured(Wire.ANALYTICS_SET_USER_PROPERTY,
                (context, args, reply) -> AnalyticsHandlers.setUserProperty(context, args, reply));
        configured(Wire.ANALYTICS_LOG_SCREEN_VIEW,
                (context, args, reply) -> AnalyticsHandlers.logScreenView(context, args, reply));
        configured(Wire.ANALYTICS_SET_CONSENT,
                (context, args, reply) -> AnalyticsHandlers.setConsent(context, args, reply));
        configured(Wire.ANALYTICS_SET_COLLECTION_ENABLED,
                (context, args, reply) -> AnalyticsHandlers.setCollectionEnabled(context, args, reply));
        configured(Wire.ANALYTICS_SET_SESSION_TIMEOUT,
                (context, args, reply) -> AnalyticsHandlers.setSessionTimeout(context, args, reply));
        configured(Wire.ANALYTICS_RESET_DATA,
                (context, args, reply) -> AnalyticsHandlers.resetData(context, args, reply));
        configured(Wire.ANALYTICS_SET_DEFAULT_EVENT_PARAMETERS,
                (context, args, reply) -> AnalyticsHandlers.setDefaultEventParameters(context, args, reply));
        configured(Wire.ANALYTICS_APP_INSTANCE_ID,
                (context, args, reply) -> AnalyticsHandlers.appInstanceId(context, args, reply));
        configured(Wire.ANALYTICS_SESSION_ID,
                (context, args, reply) -> AnalyticsHandlers.sessionId(context, args, reply));

        configured(Wire.CRASHLYTICS_LOG, (context, args, reply) -> CrashlyticsHandlers.log(context, args, reply));
        configured(Wire.CRASHLYTICS_SET_USER_ID,
                (context, args, reply) -> CrashlyticsHandlers.setUserId(context, args, reply));
        configured(Wire.CRASHLYTICS_SET_CUSTOM_KEY,
                (context, args, reply) -> CrashlyticsHandlers.setCustomKey(context, args, reply));
        configured(Wire.CRASHLYTICS_SEND_UNSENT_REPORTS,
                (context, args, reply) -> CrashlyticsHandlers.sendUnsentReports(context, args, reply));
        configured(Wire.CRASHLYTICS_DID_CRASH_DURING_PREVIOUS_EXECUTION,
                (context, args, reply) -> CrashlyticsHandlers.didCrashDuringPreviousExecution(context, args, reply));
        configured(Wire.CRASHLYTICS_RECORD_ERROR,
                (context, args, reply) -> CrashlyticsHandlers.recordError(context, args, reply));
        configured(Wire.CRASHLYTICS_CRASH, (context, args, reply) -> CrashlyticsHandlers.crash(context, args, reply));
        configured(Wire.CRASHLYTICS_SET_COLLECTION_ENABLED,
                (context, args, reply) -> CrashlyticsHandlers.setCollectionEnabled(context, args, reply));
        configured(Wire.CRASHLYTICS_IS_COLLECTION_ENABLED,
                (context, args, reply) -> CrashlyticsHandlers.isCollectionEnabled(context, args, reply));
        configured(Wire.CRASHLYTICS_CHECK_FOR_UNSENT_REPORTS,
                (context, args, reply) -> CrashlyticsHandlers.checkForUnsentReports(context, args, reply));
        configured(Wire.CRASHLYTICS_DELETE_UNSENT_REPORTS,
                (context, args, reply) -> CrashlyticsHandlers.deleteUnsentReports(context, args, reply));

        configured(Wire.PERF_START_TRACE, (context, args, reply) -> PerfHandlers.startTrace(context, args, reply));
        configured(Wire.PERF_STOP_TRACE, (context, args, reply) -> PerfHandlers.stopTrace(context, args, reply));
        configured(Wire.PERF_START_HTTP_METRIC,
                (context, args, reply) -> PerfHandlers.startHttpMetric(context, args, reply));
        configured(Wire.PERF_STOP_HTTP_METRIC,
                (context, args, reply) -> PerfHandlers.stopHttpMetric(context, args, reply));
        configured(Wire.PERF_SET_COLLECTION_ENABLED,
                (context, args, reply) -> PerfHandlers.setCollectionEnabled(context, args, reply));
        configured(Wire.PERF_IS_COLLECTION_ENABLED,
                (context, args, reply) -> PerfHandlers.isCollectionEnabled(context, args, reply));
        configured(Wire.PERF_START_SCREEN_TRACE,
                (context, args, reply) -> PerfHandlers.startScreenTrace(context, args, reply));
        configured(Wire.PERF_STOP_SCREEN_TRACE,
                (context, args, reply) -> PerfHandlers.stopScreenTrace(context, args, reply));
        configured(Wire.PERF_RECORD_HTTP_METRIC,
                (context, args, reply) -> PerfHandlers.recordHttpMetric(context, args, reply));

        configured(Wire.REMOTE_CONFIG_SET_DEFAULTS,
                (context, args, reply) -> RemoteConfigHandlers.setDefaults(context, args, reply));
        configured(Wire.REMOTE_CONFIG_GET_DEFAULTS,
                (context, args, reply) -> RemoteConfigHandlers.getDefaults(context, args, reply));
        configured(Wire.REMOTE_CONFIG_GET, (context, args, reply) -> RemoteConfigHandlers.get(context, args, reply));
        configured(Wire.REMOTE_CONFIG_FETCH_AND_ACTIVATE,
                (context, args, reply) -> RemoteConfigHandlers.fetchAndActivate(context, args, reply));
        configured(Wire.REMOTE_CONFIG_CONFIGURE,
                (context, args, reply) -> RemoteConfigHandlers.configure(context, args, reply));
        configured(Wire.REMOTE_CONFIG_FETCH,
                (context, args, reply) -> RemoteConfigHandlers.fetch(context, args, reply));
        configured(Wire.REMOTE_CONFIG_ACTIVATE,
                (context, args, reply) -> RemoteConfigHandlers.activate(context, args, reply));
        configured(Wire.REMOTE_CONFIG_ENSURE_INITIALIZED,
                (context, args, reply) -> RemoteConfigHandlers.ensureInitialized(context, args, reply));
        configured(Wire.REMOTE_CONFIG_GET_ALL,
                (context, args, reply) -> RemoteConfigHandlers.getAll(context, args, reply));
        configured(Wire.REMOTE_CONFIG_INFO, (context, args, reply) -> RemoteConfigHandlers.info(context, args, reply));
        configured(Wire.REMOTE_CONFIG_SET_CUSTOM_SIGNALS,
                (context, args, reply) -> RemoteConfigHandlers.setCustomSignals(context, args, reply));
        configured(Wire.REMOTE_CONFIG_RESET,
                (context, args, reply) -> RemoteConfigHandlers.reset(context, args, reply));
        configured(Wire.REMOTE_CONFIG_SET_DEFAULTS_FROM_RESOURCE,
                (context, args, reply) -> RemoteConfigHandlers.setDefaultsFromResource(context, args, reply));
        configured(Wire.REMOTE_CONFIG_START_UPDATES,
                (context, args, reply) -> RemoteConfigHandlers.startUpdates(context, args, reply));
        configured(Wire.REMOTE_CONFIG_STOP_UPDATES,
                (context, args, reply) -> RemoteConfigHandlers.stopUpdates(context, args, reply));

        configured(Wire.INSTALLATIONS_GET_ID,
                (context, args, reply) -> InstallationsHandlers.getId(context, args, reply));
        configured(Wire.INSTALLATIONS_GET_TOKEN,
                (context, args, reply) -> InstallationsHandlers.getToken(context, args, reply));
        configured(Wire.INSTALLATIONS_DELETE,
                (context, args, reply) -> InstallationsHandlers.delete(context, args, reply));

        configured(Wire.APP_CHECK_ACTIVATE, (context, args, reply) -> AppCheckHandlers.activate(context, args, reply));
        configured(Wire.APP_CHECK_GET_TOKEN, (context, args, reply) -> AppCheckHandlers.getToken(context, args, reply));
        configured(Wire.APP_CHECK_SET_AUTO_REFRESH,
                (context, args, reply) -> AppCheckHandlers.setAutoRefresh(context, args, reply));

        for (String name : new String[] {Wire.IN_APP_MESSAGING_TRIGGER_EVENT, Wire.IN_APP_MESSAGING_SET_SUPPRESSED,
                Wire.IN_APP_MESSAGING_SET_DATA_COLLECTION_ENABLED, Wire.IN_APP_MESSAGING_STATUS,
                Wire.IN_APP_MESSAGING_SET_CUSTOM_DISPLAY, Wire.IN_APP_MESSAGING_REPORT}) {
            configured(name, (context, args, reply) -> InAppMessagingHandlers.handle(context, name, args, reply));
        }
        for (String name : new String[] {Wire.APP_DISTRIBUTION_IS_TESTER_SIGNED_IN,
                Wire.APP_DISTRIBUTION_SIGN_IN_TESTER, Wire.APP_DISTRIBUTION_SIGN_OUT_TESTER,
                Wire.APP_DISTRIBUTION_CHECK_FOR_UPDATE, Wire.APP_DISTRIBUTION_UPDATE_IF_NEW_RELEASE_AVAILABLE}) {
            configured(name, (context, args, reply) -> AppDistributionHandlers.handle(name, reply));
        }
        for (String name : new String[] {Wire.PHONE_NUMBER_VERIFICATION_SUPPORT_INFO,
                Wire.PHONE_NUMBER_VERIFICATION_VERIFIED_NUMBER, Wire.PHONE_NUMBER_VERIFICATION_ENABLE_TEST_SESSION,
                Wire.PHONE_NUMBER_VERIFICATION_DIGITAL_CREDENTIAL_PAYLOAD,
                Wire.PHONE_NUMBER_VERIFICATION_EXCHANGE_CREDENTIAL}) {
            configured(name, (context, args, reply) ->
                    PhoneNumberVerificationHandlers.handle(context, name, args, reply));
        }
        for (String name : new String[] {Wire.AUTH_VERIFY_PHONE, Wire.AUTH_GOOGLE_SIGN_IN, Wire.AUTH_PLAY_GAMES,
                Wire.AUTH_OPEN_SESSION, Wire.AUTH_PROVIDER_SIGN_IN, Wire.AUTH_SECURE_GET, Wire.AUTH_SECURE_SET,
                Wire.AUTH_SECURE_DELETE}) {
            anytime(name, (context, args, reply) -> AuthHandlers.handle(context, name, args, reply));
        }
        anytime(Wire.STORAGE_COPY_URI, (context, args, reply) -> StorageHandlers.copyUri(context, args, reply));
    }

    private NshFirebaseHandlers() {}

    private static void anytime(String name, NshFirebaseHandler handler) {
        ENTRIES.put(name, new Entry(handler, false));
    }

    private static void configured(String name, NshFirebaseHandler handler) {
        ENTRIES.put(name, new Entry(handler, true));
    }

    public static Set<String> names() {
        return ENTRIES.keySet();
    }

    static List<String> products() {
        List<String> names = new ArrayList<>();
        for (Map.Entry<String, String> product : SDK_CLASSES.entrySet()) {
            String name = product.getKey();
            if (name.equals("core") || !isPresent(product.getValue())) continue;
            if (name.equals("inAppMessaging") && !InAppMessagingHandlers.isReady()) continue;
            if (name.equals("phoneNumberVerification") && !PhoneNumberVerificationHandlers.isReady()) continue;
            names.add(name);
        }
        return names;
    }

    static List<String> features() {
        List<String> names = new ArrayList<>(AuthHandlers.features());
        names.addAll(StorageHandlers.features());
        return names;
    }

    public static boolean isPresent(String sdkClass) {
        try {
            Class.forName(sdkClass, false, NshFirebaseHandlers.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException | LinkageError missing) {
            return false;
        }
    }

    public static void run(Context context, String name, JSONObject args, NshFirebaseReply reply) {
        String area = area(name);
        try {
            Entry entry = ENTRIES.get(name);
            if (entry == null) {
                reply.fail("core/unavailable", "no native handler for " + name);
                return;
            }
            String sdkClass = SDK_CLASSES.get(area);
            if (sdkClass != null && !isPresent(sdkClass)) {
                reply.fail("core/unavailable", "the app carries no Firebase SDK for " + name);
                return;
            }
            if (entry.needsApp) NshFirebaseCore.requireApp(context);
            entry.handler.handle(context, args, reply);
        } catch (JSONException malformed) {
            reply.fail("core/invalid-argument", name + " got an argument it cannot read");
        } catch (IllegalArgumentException refused) {
            reply.fail(area.equals("analytics") ? "analytics/invalid-argument" : "core/invalid-argument", refused);
        } catch (NoClassDefFoundError | NoSuchMethodError missing) {
            reply.fail("core/unavailable", "the app carries no Firebase SDK for " + name);
        } catch (Throwable error) {
            reply.fail(failureCode(area), error);
        }
    }

    private static String area(String name) {
        String[] parts = name.split("\\.");
        return parts.length > 1 ? parts[1] : "";
    }

    private static String failureCode(String area) {
        switch (area) {
            case "messaging": return "messaging/unknown";
            case "crashlytics": return "crashlytics/sdk-error";
            case "perf": return "perf/sdk-error";
            case "remote-config": return "remote-config/fetch-failed";
            case "installations": return "installations/request-failed";
            case "appCheck": return "app-check/token-error";
            case "inAppMessaging": return "in-app-messaging/sdk-error";
            case "phoneNumberVerification": return "pnv/unknown";
            case "appDistribution": return "app-distribution/sdk-error";
            default: return "core/host-error";
        }
    }
}
