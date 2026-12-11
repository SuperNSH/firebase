package dev.nsh.firebase;

import android.content.Context;

import dev.nsh.firebase.analytics.AnalyticsHandlers;
import dev.nsh.firebase.appcheck.AppCheckHandlers;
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
        SDK_CLASSES.put("phoneNumberVerification", "com.google.firebase.pnv.FirebasePhoneNumberVerification");

        anytime(Wire.CORE_CAPABILITIES, NshFirebaseCore::capabilities);
        anytime(Wire.CORE_CONFIGURE, NshFirebaseCore::configure);
        configured(Wire.CORE_SET_AUTOMATIC_DATA_COLLECTION_ENABLED, NshFirebaseCore::setAutomaticDataCollectionEnabled);
        anytime(Wire.CORE_PLAY_SERVICES, NshFirebaseCore::playServices);
        anytime(Wire.CORE_MAKE_PLAY_SERVICES_AVAILABLE, NshFirebaseCore::makePlayServicesAvailable);
        anytime(Wire.CORE_IS_RUNNING_IN_TEST_LAB, NshFirebaseCore::isRunningInTestLab);

        anytime(Wire.MESSAGING_CREATE_CHANNEL, MessagingHandlers::createChannel);
        configured(Wire.MESSAGING_TOKEN, MessagingHandlers::token);
        configured(Wire.MESSAGING_DELETE_TOKEN, MessagingHandlers::deleteToken);
        anytime(Wire.MESSAGING_PERMISSION, MessagingHandlers::permission);
        anytime(Wire.MESSAGING_REQUEST_PERMISSION, MessagingHandlers::requestPermission);
        anytime(Wire.MESSAGING_REGISTER_FOR_REMOTE_MESSAGES, MessagingHandlers::nothingToDo);
        anytime(Wire.MESSAGING_UNREGISTER_FOR_REMOTE_MESSAGES, MessagingHandlers::nothingToDo);
        anytime(Wire.MESSAGING_IS_REGISTERED_FOR_REMOTE_MESSAGES, MessagingHandlers::isRegisteredForRemoteMessages);
        anytime(Wire.MESSAGING_INITIAL_MESSAGE, MessagingHandlers::initialMessage);
        anytime(Wire.MESSAGING_SET_FOREGROUND_PRESENTATION, MessagingHandlers::setForegroundPresentation);
        configured(Wire.MESSAGING_SUBSCRIBE, MessagingHandlers::subscribe);
        configured(Wire.MESSAGING_UNSUBSCRIBE, MessagingHandlers::unsubscribe);
        configured(Wire.MESSAGING_IS_AUTO_INIT_ENABLED, MessagingHandlers::isAutoInitEnabled);
        configured(Wire.MESSAGING_SET_AUTO_INIT_ENABLED, MessagingHandlers::setAutoInitEnabled);
        configured(Wire.MESSAGING_REGISTER, MessagingHandlers::register);
        configured(Wire.MESSAGING_UNREGISTER, MessagingHandlers::unregister);
        configured(Wire.MESSAGING_SET_DELIVERY_METRICS_EXPORT, MessagingHandlers::setDeliveryMetricsExport);
        configured(Wire.MESSAGING_IS_DELIVERY_METRICS_EXPORT, MessagingHandlers::isDeliveryMetricsExport);
        configured(Wire.MESSAGING_SET_NOTIFICATION_DELEGATION, MessagingHandlers::setNotificationDelegation);
        configured(Wire.MESSAGING_IS_NOTIFICATION_DELEGATION, MessagingHandlers::isNotificationDelegation);
        anytime(Wire.MESSAGING_BACKGROUND_DONE, MessagingHandlers::nothingToDo);
        anytime(Wire.MESSAGING_SHOW, MessagingHandlers::show);
        anytime(Wire.MESSAGING_CLOSE, MessagingHandlers::close);
        anytime(Wire.MESSAGING_SET_BADGE, MessagingHandlers::setBadge);

        configured(Wire.ANALYTICS_LOG_EVENT, AnalyticsHandlers::logEvent);
        configured(Wire.ANALYTICS_SET_USER_ID, AnalyticsHandlers::setUserId);
        configured(Wire.ANALYTICS_SET_USER_PROPERTY, AnalyticsHandlers::setUserProperty);
        configured(Wire.ANALYTICS_LOG_SCREEN_VIEW, AnalyticsHandlers::logScreenView);
        configured(Wire.ANALYTICS_SET_CONSENT, AnalyticsHandlers::setConsent);
        configured(Wire.ANALYTICS_SET_COLLECTION_ENABLED, AnalyticsHandlers::setCollectionEnabled);
        configured(Wire.ANALYTICS_SET_SESSION_TIMEOUT, AnalyticsHandlers::setSessionTimeout);
        configured(Wire.ANALYTICS_RESET_DATA, AnalyticsHandlers::resetData);
        configured(Wire.ANALYTICS_SET_DEFAULT_EVENT_PARAMETERS, AnalyticsHandlers::setDefaultEventParameters);
        configured(Wire.ANALYTICS_APP_INSTANCE_ID, AnalyticsHandlers::appInstanceId);
        configured(Wire.ANALYTICS_SESSION_ID, AnalyticsHandlers::sessionId);

        configured(Wire.CRASHLYTICS_LOG, CrashlyticsHandlers::log);
        configured(Wire.CRASHLYTICS_SET_USER_ID, CrashlyticsHandlers::setUserId);
        configured(Wire.CRASHLYTICS_SET_CUSTOM_KEY, CrashlyticsHandlers::setCustomKey);
        configured(Wire.CRASHLYTICS_SEND_UNSENT_REPORTS, CrashlyticsHandlers::sendUnsentReports);
        configured(Wire.CRASHLYTICS_DID_CRASH_DURING_PREVIOUS_EXECUTION,
                CrashlyticsHandlers::didCrashDuringPreviousExecution);
        configured(Wire.CRASHLYTICS_RECORD_ERROR, CrashlyticsHandlers::recordError);
        configured(Wire.CRASHLYTICS_CRASH, CrashlyticsHandlers::crash);
        configured(Wire.CRASHLYTICS_SET_COLLECTION_ENABLED, CrashlyticsHandlers::setCollectionEnabled);
        configured(Wire.CRASHLYTICS_IS_COLLECTION_ENABLED, CrashlyticsHandlers::isCollectionEnabled);
        configured(Wire.CRASHLYTICS_CHECK_FOR_UNSENT_REPORTS, CrashlyticsHandlers::checkForUnsentReports);
        configured(Wire.CRASHLYTICS_DELETE_UNSENT_REPORTS, CrashlyticsHandlers::deleteUnsentReports);

        configured(Wire.PERF_START_TRACE, PerfHandlers::startTrace);
        configured(Wire.PERF_STOP_TRACE, PerfHandlers::stopTrace);
        configured(Wire.PERF_START_HTTP_METRIC, PerfHandlers::startHttpMetric);
        configured(Wire.PERF_STOP_HTTP_METRIC, PerfHandlers::stopHttpMetric);
        configured(Wire.PERF_SET_COLLECTION_ENABLED, PerfHandlers::setCollectionEnabled);
        configured(Wire.PERF_IS_COLLECTION_ENABLED, PerfHandlers::isCollectionEnabled);
        configured(Wire.PERF_START_SCREEN_TRACE, PerfHandlers::startScreenTrace);
        configured(Wire.PERF_STOP_SCREEN_TRACE, PerfHandlers::stopScreenTrace);
        configured(Wire.PERF_RECORD_HTTP_METRIC, PerfHandlers::recordHttpMetric);

        configured(Wire.REMOTE_CONFIG_SET_DEFAULTS, RemoteConfigHandlers::setDefaults);
        configured(Wire.REMOTE_CONFIG_GET_DEFAULTS, RemoteConfigHandlers::getDefaults);
        configured(Wire.REMOTE_CONFIG_GET, RemoteConfigHandlers::get);
        configured(Wire.REMOTE_CONFIG_FETCH_AND_ACTIVATE, RemoteConfigHandlers::fetchAndActivate);
        configured(Wire.REMOTE_CONFIG_CONFIGURE, RemoteConfigHandlers::configure);
        configured(Wire.REMOTE_CONFIG_FETCH, RemoteConfigHandlers::fetch);
        configured(Wire.REMOTE_CONFIG_ACTIVATE, RemoteConfigHandlers::activate);
        configured(Wire.REMOTE_CONFIG_ENSURE_INITIALIZED, RemoteConfigHandlers::ensureInitialized);
        configured(Wire.REMOTE_CONFIG_GET_ALL, RemoteConfigHandlers::getAll);
        configured(Wire.REMOTE_CONFIG_INFO, RemoteConfigHandlers::info);
        configured(Wire.REMOTE_CONFIG_SET_CUSTOM_SIGNALS, RemoteConfigHandlers::setCustomSignals);
        configured(Wire.REMOTE_CONFIG_RESET, RemoteConfigHandlers::reset);
        configured(Wire.REMOTE_CONFIG_SET_DEFAULTS_FROM_RESOURCE, RemoteConfigHandlers::setDefaultsFromResource);
        configured(Wire.REMOTE_CONFIG_START_UPDATES, RemoteConfigHandlers::startUpdates);
        configured(Wire.REMOTE_CONFIG_STOP_UPDATES, RemoteConfigHandlers::stopUpdates);

        configured(Wire.INSTALLATIONS_GET_ID, InstallationsHandlers::getId);
        configured(Wire.INSTALLATIONS_GET_TOKEN, InstallationsHandlers::getToken);
        configured(Wire.INSTALLATIONS_DELETE, InstallationsHandlers::delete);

        configured(Wire.APP_CHECK_ACTIVATE, AppCheckHandlers::activate);
        configured(Wire.APP_CHECK_GET_TOKEN, AppCheckHandlers::getToken);
        configured(Wire.APP_CHECK_SET_AUTO_REFRESH, AppCheckHandlers::setAutoRefresh);

        for (String name : new String[] {Wire.IN_APP_MESSAGING_TRIGGER_EVENT, Wire.IN_APP_MESSAGING_SET_SUPPRESSED,
                Wire.IN_APP_MESSAGING_SET_DATA_COLLECTION_ENABLED, Wire.IN_APP_MESSAGING_STATUS,
                Wire.IN_APP_MESSAGING_SET_CUSTOM_DISPLAY, Wire.IN_APP_MESSAGING_REPORT}) {
            configured(name, (context, args, reply) -> InAppMessagingHandlers.handle(context, name, args, reply));
        }
        for (String name : new String[] {Wire.PHONE_NUMBER_VERIFICATION_SUPPORT_INFO,
                Wire.PHONE_NUMBER_VERIFICATION_VERIFIED_NUMBER, Wire.PHONE_NUMBER_VERIFICATION_ENABLE_TEST_SESSION,
                Wire.PHONE_NUMBER_VERIFICATION_DIGITAL_CREDENTIAL_PAYLOAD,
                Wire.PHONE_NUMBER_VERIFICATION_EXCHANGE_CREDENTIAL}) {
            configured(name, (context, args, reply) ->
                    PhoneNumberVerificationHandlers.handle(context, name, args, reply));
        }
        for (String name : new String[] {Wire.AUTH_VERIFY_PHONE, Wire.AUTH_GOOGLE_SIGN_IN, Wire.AUTH_PLAY_GAMES,
                Wire.AUTH_OPEN_SESSION, Wire.AUTH_SECURE_GET, Wire.AUTH_SECURE_SET, Wire.AUTH_SECURE_DELETE}) {
            anytime(name, (context, args, reply) -> AuthHandlers.handle(context, name, args, reply));
        }
        anytime(Wire.STORAGE_COPY_URI, StorageHandlers::copyUri);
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
            default: return "core/host-error";
        }
    }
}
