package dev.nsh.firebase;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.analytics.FirebaseAnalytics;
import com.google.firebase.appcheck.AppCheckProviderFactory;
import com.google.firebase.appcheck.FirebaseAppCheck;
import com.google.firebase.appcheck.debug.DebugAppCheckProviderFactory;
import com.google.firebase.appcheck.internal.DefaultFirebaseAppCheck;
import com.google.firebase.crashlytics.FirebaseCrashlytics;
import com.google.firebase.firestore.DocumentSnapshot;
import com.google.firebase.firestore.FirebaseFirestore;
import com.google.firebase.firestore.Query;
import com.google.firebase.firestore.SetOptions;
import com.google.firebase.functions.FirebaseFunctions;
import com.google.firebase.installations.FirebaseInstallations;
import com.google.firebase.messaging.FirebaseMessaging;
import com.google.firebase.perf.FirebasePerformance;
import com.google.firebase.perf.metrics.HttpMetric;
import com.google.firebase.perf.metrics.Trace;
import com.google.firebase.remoteconfig.FirebaseRemoteConfig;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigValue;

import org.json.JSONArray;
import org.json.JSONObject;

import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

public final class NshFirebase {
    private static final String TAG = "NshFirebase";
    private static final String CHANNEL = "dev.nsh.firebase.notifications";
    private static final String PRESS_EXTRA = "dev.nsh.firebase.NOTIFICATION";
    private static final String PREFS = "dev.nsh.firebase.messaging";
    private static final String PREF_ASKED = "asked";
    private static final String PREF_BADGE = "badge";
    private static final String PREF_PENDING = "pending";
    private static final int PENDING_MAX = 100;
    private static final int NOTIFICATION_ID = 1;
    private static final String SILENT_GROUP = "dev.nsh.firebase.silent";

    private static final Set<String> WITHOUT_FIREBASE = Set.of(
            "firebase.messaging.permission", "firebase.messaging.requestPermission",
            "firebase.messaging.show", "firebase.messaging.close", "firebase.messaging.setBadge");

    interface Reply {
        void resolve(Object value);

        void reject(String message);
    }

    private static WeakReference<Context> appContext;
    private static WeakReference<com.longbridge.nsh.NshView> viewRef;
    private static WeakReference<Context> viewContext;
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static final Map<String, Trace> traces = new HashMap<>();
    private static AppCheckProviderFactory replacedByDebug;
    private static Listener listener;

    public interface Listener {
        void onEvent(String line);
    }

    public static void setListener(Listener value) {
        listener = value;
    }

    static void report(String line) {
        Log.d(TAG, line);
        Listener l = listener;
        if (l != null) l.onEvent(line);
    }

    private NshFirebase() {}

    public static synchronized boolean init(Context context) {
        ensureChannel(context);
        if (FirebaseApp.getApps(context).isEmpty()) {
            FirebaseOptions options = optionsFromAssets(context);
            if (options == null) {
                report("Firebase is not configured: the app has no readable google-services.json asset and no Firebase resources");
                return false;
            }
            FirebaseApp.initializeApp(context, options);
            report("FirebaseApp initialized (project " + options.getProjectId() + ")");
        }
        try {
            useAppCheck(false);
        } catch (RuntimeException | LinkageError e) {
            Log.w(TAG, "cannot install the App Check provider", e);
        }
        return true;
    }

    private static void ensureChannel(Context context) {
        if (Build.VERSION.SDK_INT < 26) return;
        NotificationManager manager = manager(context);
        if (manager.getNotificationChannel(CHANNEL) != null) return;
        NotificationChannel channel = new NotificationChannel(CHANNEL, "Notifications", NotificationManager.IMPORTANCE_HIGH);
        channel.setShowBadge(true);
        manager.createNotificationChannel(channel);
    }

    private static FirebaseOptions optionsFromAssets(Context context) {
        try (java.io.InputStream in = context.getAssets().open("google-services.json")) {
            byte[] buffer = new byte[8192];
            StringBuilder text = new StringBuilder();
            int n;
            while ((n = in.read(buffer)) > 0) text.append(new String(buffer, 0, n));
            JSONObject json = new JSONObject(text.toString());
            JSONObject info = json.getJSONObject("project_info");
            JSONObject client = json.getJSONArray("client").getJSONObject(0);
            JSONObject clientInfo = client.getJSONObject("client_info");
            String apiKey = client.getJSONArray("api_key").getJSONObject(0).getString("current_key");
            return new FirebaseOptions.Builder()
                    .setApplicationId(clientInfo.getString("mobilesdk_app_id"))
                    .setApiKey(apiKey)
                    .setProjectId(info.getString("project_id"))
                    .setGcmSenderId(info.getString("project_number"))
                    .setStorageBucket(info.optString("storage_bucket", null))
                    .build();
        } catch (Exception e) {
            return null;
        }
    }

    public static void register(com.longbridge.nsh.NshView nsh) {
        viewRef = new WeakReference<>(nsh);
        attach(nsh.getContext());

        String[] names = {
                "firebase.messaging.token", "firebase.messaging.permission",
                "firebase.messaging.requestPermission", "firebase.messaging.show",
                "firebase.messaging.close", "firebase.messaging.setBadge",
                "firebase.messaging.subscribe", "firebase.messaging.unsubscribe",
                "firebase.analytics.logEvent", "firebase.analytics.setUserId",
                "firebase.analytics.setUserProperty", "firebase.analytics.logScreenView",
                "firebase.analytics.setConsent", "firebase.analytics.setDebugViewEnabled",
                "firebase.perf.startTrace", "firebase.perf.stopTrace",
                "firebase.perf.recordHttpMetric",
                "firebase.firestore.getDoc", "firebase.firestore.setDoc",
                "firebase.firestore.addDoc", "firebase.firestore.deleteDoc",
                "firebase.firestore.runQuery",
                "firebase.remote-config.setDefaults", "firebase.remote-config.getDefaults",
                "firebase.remote-config.fetchAndActivate", "firebase.remote-config.get",
                "firebase.crashlytics.log", "firebase.crashlytics.setUserId",
                "firebase.crashlytics.setCustomKey", "firebase.crashlytics.recordError",
                "firebase.crashlytics.sendUnsentReports",
                "firebase.crashlytics.didCrashDuringPreviousExecution",
                "firebase.installations.getId", "firebase.installations.getToken",
                "firebase.appCheck.getToken",
                "firebase.functions.call",
        };
        for (String name : names) nsh.handle(name, (data, reply) -> handle(name, data, reply));
    }

    static void attach(Context context) {
        viewContext = new WeakReference<>(context);
        appContext = new WeakReference<>(context.getApplicationContext());
    }

    public static void appLoaded() {
        main.post(NshFirebase::drainPending);
    }

    private static void handle(String name, Object data, com.longbridge.nsh.NshHostReply answer) {
        Map<?, ?> args = data instanceof Map ? (Map<?, ?>) data : null;
        Reply reply = new Reply() {
            @Override
            public void resolve(Object value) {
                answer.resolve(value);
            }

            @Override
            public void reject(String message) {
                answer.reject(message);
            }
        };
        report("handle " + name);
        main.post(() -> dispatch(name, args, reply));
    }

    static void dispatch(String name, Map<?, ?> args, Reply reply) {
        Context context = appContext != null ? appContext.get() : null;
        try {
            if (!WITHOUT_FIREBASE.contains(name) && FirebaseApp.getApps(context).isEmpty()) {
                reply.reject(name + ": Firebase is not configured; call NshFirebase.init first");
                return;
            }
            switch (name) {
                case "firebase.messaging.token": token(reply); break;
                case "firebase.messaging.permission":
                    reply.resolve(map("permission", permission(context)));
                    break;
                case "firebase.messaging.requestPermission":
                    requestPermission(context, reply);
                    break;
                case "firebase.messaging.show": {
                    boolean shown = show(context, str(args, "id"), str(args, "title"),
                            str(args, "body"), bool(args, "silent"));
                    reply.resolve(shown);
                    break;
                }
                case "firebase.messaging.close": {
                    manager(context).cancel(str(args, "id"), NOTIFICATION_ID);
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.messaging.setBadge": {
                    int count = (int) number(args, "count");
                    prefs(context).edit().putInt(PREF_BADGE, count).apply();
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.messaging.subscribe": topic(args, reply, true); break;
                case "firebase.messaging.unsubscribe": topic(args, reply, false); break;
                case "firebase.analytics.logEvent": {
                    Bundle params = bundle(args == null ? null : args.get("params"));
                    FirebaseAnalytics.getInstance(context).logEvent(str(args, "name"), params);
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.analytics.setUserId": {
                    FirebaseAnalytics.getInstance(context).setUserId(HandlerArguments.userId(args));
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.analytics.setUserProperty": {
                    FirebaseAnalytics.getInstance(context).setUserProperty(
                            HandlerArguments.userPropertyName(args), HandlerArguments.userPropertyValue(args));
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.analytics.logScreenView": {
                    Bundle params = new Bundle();
                    params.putString(FirebaseAnalytics.Param.SCREEN_NAME, HandlerArguments.screenName(args));
                    String screenClass = HandlerArguments.screenClass(args);
                    if (screenClass != null) params.putString(FirebaseAnalytics.Param.SCREEN_CLASS, screenClass);
                    FirebaseAnalytics.getInstance(context).logEvent(FirebaseAnalytics.Event.SCREEN_VIEW, params);
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.analytics.setConsent": {
                    FirebaseAnalytics.getInstance(context).setConsent(HandlerArguments.consent(args));
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.analytics.setDebugViewEnabled":
                    reply.reject("firebase.analytics.setDebugViewEnabled: an app cannot switch DebugView; run "
                            + "adb shell setprop debug.firebase.analytics.app " + context.getPackageName());
                    break;
                case "firebase.perf.startTrace": {
                    Trace trace = FirebasePerformance.startTrace(str(args, "name"));
                    String id = UUID.randomUUID().toString();
                    traces.put(id, trace);
                    reply.resolve(map("id", id));
                    break;
                }
                case "firebase.perf.stopTrace": {
                    String id = str(args, "id");
                    Trace trace = traces.remove(id);
                    if (trace == null) {
                        reply.reject("firebase/perf: no open trace with id " + id);
                        break;
                    }
                    trace.stop();
                    reply.resolve(Boolean.TRUE);
                    break;
                }
                case "firebase.perf.recordHttpMetric": recordHttpMetric(args, reply); break;
                case "firebase.firestore.getDoc": firestoreGetDoc(args, reply); break;
                case "firebase.firestore.setDoc": firestoreSetDoc(args, reply); break;
                case "firebase.firestore.addDoc": firestoreAddDoc(args, reply); break;
                case "firebase.firestore.deleteDoc": firestoreDeleteDoc(args, reply); break;
                case "firebase.firestore.runQuery": firestoreRunQuery(args, reply); break;
                case "firebase.remote-config.setDefaults": remoteConfigSetDefaults(args, reply); break;
                case "firebase.remote-config.getDefaults": remoteConfigGetDefaults(reply); break;
                case "firebase.remote-config.fetchAndActivate": remoteConfigFetchAndActivate(reply); break;
                case "firebase.remote-config.get": remoteConfigGet(args, reply); break;
                case "firebase.crashlytics.log":
                    FirebaseCrashlytics.getInstance().log(str(args, "message"));
                    reply.resolve(Boolean.TRUE);
                    break;
                case "firebase.crashlytics.setUserId":
                    FirebaseCrashlytics.getInstance().setUserId(str(args, "id"));
                    reply.resolve(Boolean.TRUE);
                    break;
                case "firebase.crashlytics.setCustomKey":
                    crashlyticsSetCustomKey(args);
                    reply.resolve(Boolean.TRUE);
                    break;
                case "firebase.crashlytics.recordError": crashlyticsRecordError(args); reply.resolve(Boolean.TRUE); break;
                case "firebase.crashlytics.sendUnsentReports":
                    FirebaseCrashlytics.getInstance().sendUnsentReports();
                    reply.resolve(Boolean.TRUE);
                    break;
                case "firebase.crashlytics.didCrashDuringPreviousExecution":
                    reply.resolve(map("crashed",
                            FirebaseCrashlytics.getInstance().didCrashOnPreviousExecution()));
                    break;
                case "firebase.installations.getId":
                    FirebaseInstallations.getInstance().getId()
                            .addOnSuccessListener(id -> reply.resolve(map("id", id)))
                            .addOnFailureListener(e -> reply.reject(
                                    "firebase/installations: getId failed: " + e.getMessage()));
                    break;
                case "firebase.installations.getToken":
                    FirebaseInstallations.getInstance().getToken(false)
                            .addOnSuccessListener(result -> reply.resolve(map("token", result.getToken())))
                            .addOnFailureListener(e -> reply.reject(
                                    "firebase/installations: getToken failed: " + e.getMessage()));
                    break;
                case "firebase.appCheck.getToken": appCheckGetToken(args, reply); break;
                case "firebase.functions.call": functionsCall(args, reply); break;
                default: reply.reject("firebase/unimplemented: " + name);
            }
        } catch (Throwable e) {
            reply.reject(name + " failed: " + e.getMessage());
        }
    }

    private static void token(Reply reply) {
        FirebaseMessaging messaging = FirebaseMessaging.getInstance();
        messaging.getToken().addOnSuccessListener(token -> reply.resolve(map("token", token)))
                .addOnFailureListener(e -> reply.reject("firebase/token: FCM registration failed: " + e.getMessage()));
    }

    private static void topic(Map<?, ?> args, Reply reply, boolean subscribe) {
        String topicName = str(args, "topic");
        FirebaseMessaging messaging = FirebaseMessaging.getInstance();
        com.google.android.gms.tasks.Task<Void> task = subscribe
                ? messaging.subscribeToTopic(topicName)
                : messaging.unsubscribeFromTopic(topicName);
        task.addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject("firebase/topics: " + (subscribe ? "subscribe " : "unsubscribe ") + topicName + " failed: " + e.getMessage()));
    }

    private static void recordHttpMetric(Map<?, ?> args, Reply reply) {
        if (!HandlerArguments.isTimed(args)) {
            report("firebase.perf.recordHttpMetric: not recorded, it has no durationMs");
            reply.resolve(Boolean.FALSE);
            return;
        }
        HandlerArguments.HttpMetricArguments event = HandlerArguments.httpMetric(args);
        HttpMetric metric = FirebasePerformance.getInstance().newHttpMetric(event.url, event.method);
        if (event.status != null) metric.setHttpResponseCode(event.status.intValue());
        if (event.requestBytes != null) metric.setRequestPayloadSize(event.requestBytes.longValue());
        if (event.responseBytes != null) metric.setResponsePayloadSize(event.responseBytes.longValue());
        long started = SystemClock.elapsedRealtime();
        metric.start();
        // why: the SDK takes no duration, it only times start to stop.
        main.postDelayed(() -> {
            if (!event.matches(SystemClock.elapsedRealtime() - started)) {
                reply.reject("firebase.perf.recordHttpMetric: the app was too busy to time the metric");
                return;
            }
            metric.stop();
            reply.resolve(Boolean.TRUE);
        }, event.durationMs);
    }

    private static void firestoreGetDoc(Map<?, ?> args, Reply reply) {
        String path = str(args, "path");
        if (path.isEmpty()) {
            reply.reject("firebase/firestore: getDoc needs a path");
            return;
        }
        FirebaseFirestore.getInstance().document(path).get()
                .addOnSuccessListener(doc -> {
                    Map<String, Object> out = new HashMap<>();
                    out.put("exists", doc.exists());
                    out.put("data", doc.getData());
                    reply.resolve(out);
                })
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: getDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreSetDoc(Map<?, ?> args, Reply reply) {
        String path = str(args, "path");
        Object data = args == null ? null : args.get("data");
        if (path.isEmpty() || !(data instanceof Map)) {
            reply.reject("firebase/firestore: setDoc needs a path and a data object");
            return;
        }
        @SuppressWarnings("unchecked")
        com.google.android.gms.tasks.Task<Void> task = bool(args, "merge")
                ? FirebaseFirestore.getInstance().document(path).set((Map<String, Object>) data, SetOptions.merge())
                : FirebaseFirestore.getInstance().document(path).set((Map<String, Object>) data);
        task.addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: setDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreAddDoc(Map<?, ?> args, Reply reply) {
        String collectionPath = str(args, "collectionPath");
        Object data = args == null ? null : args.get("data");
        if (collectionPath.isEmpty() || !(data instanceof Map)) {
            reply.reject("firebase/firestore: addDoc needs a collectionPath and a data object");
            return;
        }
        @SuppressWarnings("unchecked")
        com.google.android.gms.tasks.Task<com.google.firebase.firestore.DocumentReference> task =
                FirebaseFirestore.getInstance().collection(collectionPath).add((Map<String, Object>) data);
        task.addOnSuccessListener(ref -> reply.resolve(map("id", ref.getId())))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: addDoc " + collectionPath + " failed: " + e.getMessage()));
    }

    private static void firestoreDeleteDoc(Map<?, ?> args, Reply reply) {
        String path = str(args, "path");
        if (path.isEmpty()) {
            reply.reject("firebase/firestore: deleteDoc needs a path");
            return;
        }
        FirebaseFirestore.getInstance().document(path).delete()
                .addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: deleteDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreRunQuery(Map<?, ?> args, Reply reply) {
        String collectionPath = str(args, "collectionPath");
        if (collectionPath.isEmpty()) {
            reply.reject("firebase/firestore: runQuery needs a collectionPath");
            return;
        }
        Query query = FirebaseFirestore.getInstance().collection(collectionPath);
        Map<?, ?> cond = mapArg(args, "where");
        if (cond != null) {
            String field = str(cond, "field");
            String op = str(cond, "op");
            Object value = cond.get("value");
            switch (op) {
                case "==": query = query.whereEqualTo(field, value); break;
                case "!=": query = query.whereNotEqualTo(field, value); break;
                case "<": query = query.whereLessThan(field, value); break;
                case "<=": query = query.whereLessThanOrEqualTo(field, value); break;
                case ">": query = query.whereGreaterThan(field, value); break;
                case ">=": query = query.whereGreaterThanOrEqualTo(field, value); break;
                case "array-contains": query = query.whereArrayContains(field, value); break;
                case "in": query = query.whereIn(field, objectList(value)); break;
                case "not-in": query = query.whereNotIn(field, objectList(value)); break;
                case "array-contains-any": query = query.whereArrayContainsAny(field, objectList(value)); break;
                default:
                    reply.reject("firebase/firestore: unknown where op " + op);
                    return;
            }
        }
        Map<?, ?> order = mapArg(args, "orderBy");
        if (order != null && !str(order, "field").isEmpty()) {
            query = query.orderBy(str(order, "field"),
                    "desc".equals(str(order, "direction"))
                            ? Query.Direction.DESCENDING : Query.Direction.ASCENDING);
        }
        Number limit = (Number) (args == null ? null : args.get("limit"));
        if (limit != null) query = query.limit(limit.intValue());
        query.get()
                .addOnSuccessListener(snapshot -> {
                    List<Map<String, Object>> docs = new ArrayList<>();
                    for (DocumentSnapshot doc : snapshot.getDocuments()) {
                        Map<String, Object> entry = new HashMap<>();
                        entry.put("id", doc.getId());
                        entry.put("data", doc.getData());
                        docs.add(entry);
                    }
                    reply.resolve(map("docs", docs));
                })
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: runQuery " + collectionPath + " failed: " + e.getMessage()));
    }

    private static void remoteConfigSetDefaults(Map<?, ?> args, Reply reply) {
        Map<?, ?> raw = mapArg(args, "map");
        if (raw == null) {
            reply.reject("firebase/remote-config: setDefaults needs a map");
            return;
        }
        Map<String, Object> defaults = new HashMap<>();
        for (Map.Entry<?, ?> entry : raw.entrySet()) {
            Object value = entry.getValue();
            if (value != null && value != JSONObject.NULL) {
                defaults.put(String.valueOf(entry.getKey()), value);
            }
        }
        FirebaseRemoteConfig.getInstance().setDefaultsAsync(defaults)
                .addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/remote-config: setDefaults failed: " + e.getMessage()));
    }

    private static void remoteConfigGetDefaults(Reply reply) {
        Map<String, Object> map = new HashMap<>();
        for (Map.Entry<String, FirebaseRemoteConfigValue> entry
                : FirebaseRemoteConfig.getInstance().getAll().entrySet()) {
            if (entry.getValue().getSource() != FirebaseRemoteConfig.VALUE_SOURCE_DEFAULT) continue;
            map.put(entry.getKey(), canonicalJsonValue(entry.getValue().asString()));
        }
        reply.resolve(map("map", map));
    }

    private static void remoteConfigFetchAndActivate(Reply reply) {
        FirebaseRemoteConfig.getInstance().fetchAndActivate()
                .addOnSuccessListener(activated -> {
                    Map<String, Object> out = new HashMap<>();
                    out.put("activated", activated);
                    out.put("lastFetchStatus", fetchStatusName(
                            FirebaseRemoteConfig.getInstance().getInfo().getLastFetchStatus()));
                    reply.resolve(out);
                })
                .addOnFailureListener(e -> reply.reject(
                        "firebase/remote-config: fetchAndActivate failed: " + e.getMessage()));
    }

    private static void remoteConfigGet(Map<?, ?> args, Reply reply) {
        FirebaseRemoteConfigValue value =
                FirebaseRemoteConfig.getInstance().getValue(str(args, "key"));
        boolean unset = value.getSource() == FirebaseRemoteConfig.VALUE_SOURCE_STATIC;
        reply.resolve(map("value", unset ? null : value.asString()));
    }

    private static void crashlyticsSetCustomKey(Map<?, ?> args) {
        String key = str(args, "key");
        Object value = args == null ? null : args.get("value");
        FirebaseCrashlytics crashlytics = FirebaseCrashlytics.getInstance();
        if (value instanceof Boolean) {
            crashlytics.setCustomKey(key, (Boolean) value);
        } else if (value instanceof Number) {
            double d = ((Number) value).doubleValue();
            if (d == Math.rint(d) && !Double.isInfinite(d) && Math.abs(d) < 9.2e18) {
                crashlytics.setCustomKey(key, (long) d);
            } else {
                crashlytics.setCustomKey(key, d);
            }
        } else {
            crashlytics.setCustomKey(key, value == null ? "" : String.valueOf(value));
        }
    }

    private static void crashlyticsRecordError(Map<?, ?> args) {
        String message = str(args, "message");
        long code = number(args, "code");
        RecordedError error = new RecordedError(code, message);
        String stack = str(args, "stack", "");
        error.setStackTrace(stack.isEmpty() ? new StackTraceElement[0] : stackFrames(stack));
        FirebaseCrashlytics.getInstance().recordException(error);
    }

    private static void appCheckGetToken(Map<?, ?> args, Reply reply) {
        useAppCheck(bool(args, "debug"));
        FirebaseAppCheck.getInstance().getAppCheckToken(false)
                .addOnSuccessListener(token -> reply.resolve(map("token", token.getToken())))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/app-check: getToken failed: " + e.getMessage()));
    }

    private static void useAppCheck(boolean debug) {
        FirebaseAppCheck appCheck = FirebaseAppCheck.getInstance();
        AppCheckProviderFactory installed =
                ((DefaultFirebaseAppCheck) appCheck).getInstalledAppCheckProviderFactory();
        boolean debugging = installed instanceof DebugAppCheckProviderFactory;
        AppCheckProviderFactory wanted = null;
        if (debug && !debugging) {
            wanted = DebugAppCheckProviderFactory.getInstance();
            replacedByDebug = installed;
        } else if (!debug && debugging) {
            wanted = replacedByDebug;
            replacedByDebug = null;
        } else if (installed == null) {
            wanted = playIntegrityFactory();
        }
        if (wanted != null) appCheck.installAppCheckProviderFactory(wanted);
    }

    // why: firebase-appcheck-playintegrity is an optional dependency of the app, so nothing here may link to it.
    private static AppCheckProviderFactory playIntegrityFactory() {
        try {
            return (AppCheckProviderFactory) Class
                    .forName("com.google.firebase.appcheck.playintegrity.PlayIntegrityAppCheckProviderFactory")
                    .getMethod("getInstance").invoke(null);
        } catch (ClassNotFoundException absent) {
            return null;
        } catch (ReflectiveOperationException | LinkageError e) {
            Log.w(TAG, "cannot use Play Integrity", e);
            return null;
        }
    }

    private static void functionsCall(Map<?, ?> args, Reply reply) {
        String name = str(args, "name");
        if (name.isEmpty()) {
            reply.reject("firebase/functions: call needs a name");
            return;
        }
        FirebaseFunctions.getInstance().getHttpsCallable(name)
                .call(args == null ? null : args.get("data"))
                .addOnSuccessListener(result -> reply.resolve(map("result", result.getData())))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/functions: call " + name + " failed: " + e.getMessage()));
    }

    static String fetchStatusName(int status) {
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_SUCCESS) return "success";
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_FAILURE) return "failure";
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_THROTTLED) return "throttled";
        return "no_fetch_yet";
    }

    private static Object canonicalJsonValue(String raw) {
        if (raw.equals("true")) return Boolean.TRUE;
        if (raw.equals("false")) return Boolean.FALSE;
        try {
            return Long.parseLong(raw);
        } catch (NumberFormatException notALong) {
            try {
                return Double.parseDouble(raw);
            } catch (NumberFormatException notADouble) {
                return raw;
            }
        }
    }

    private static Map<?, ?> mapArg(Map<?, ?> args, String key) {
        Object value = args == null ? null : args.get(key);
        return value instanceof Map ? (Map<?, ?>) value : null;
    }

    @SuppressWarnings("unchecked")
    private static List<Object> objectList(Object value) {
        return value instanceof List ? (List<Object>) value : new ArrayList<>();
    }

    private static StackTraceElement[] stackFrames(String stack) {
        List<StackTraceElement> frames = new ArrayList<>();
        for (String line : stack.split("\n")) {
            line = line.trim();
            if (line.startsWith("at ")) line = line.substring(3);
            int open = line.indexOf('(');
            int close = line.lastIndexOf(')');
            if (open >= 0 && close > open) {
                frames.add(new StackTraceElement("", line.substring(0, open).trim(),
                        line.substring(open + 1, close), -1));
            } else if (!line.isEmpty()) {
                frames.add(new StackTraceElement("", line, null, -1));
            }
        }
        return frames.toArray(new StackTraceElement[0]);
    }

    private static final class RecordedError extends Exception {
        RecordedError(long code, String message) {
            super("firebase/" + code + ": " + message);
        }
    }

    static void onTokenRefreshed(Context context, String token) {
        report("token refreshed");
        main.post(() -> {
            try {
                sendOrQueue(context, "firebase.messaging.tokenRefreshed", new JSONObject().put("token", token));
            } catch (Exception e) {
                Log.w(TAG, "cannot deliver token refresh", e);
            }
        });
    }

    public static void onMessageReceived(Context context, com.google.firebase.messaging.RemoteMessage message) {
        JSONObject payload = new JSONObject();
        try {
            if (message.getMessageId() != null) payload.put("messageId", message.getMessageId());
            payload.put("data", new JSONObject(message.getData()));
            if (message.getNotification() != null) {
                JSONObject notification = new JSONObject();
                notification.put("title", message.getNotification().getTitle() == null ? "" : message.getNotification().getTitle());
                notification.put("body", message.getNotification().getBody() == null ? "" : message.getNotification().getBody());
                payload.put("notification", notification);
            } else {
                payload.put("notification", JSONObject.NULL);
            }
            if (message.getSentTime() > 0) payload.put("sentTime", message.getSentTime());
        } catch (Exception e) {
            Log.w(TAG, "cannot serialize the message", e);
            return;
        }

        if (message.getNotification() != null) {
            String id = message.getData().containsKey("id")
                    ? message.getData().get("id")
                    : (message.getMessageId() != null ? message.getMessageId() : String.valueOf(message.getSentTime()));
            main.post(() -> show(context, id,
                    message.getNotification().getTitle() == null ? "" : message.getNotification().getTitle(),
                    message.getNotification().getBody() == null ? "" : message.getNotification().getBody(),
                    false));
        }
        main.post(() -> sendOrQueue(context, "firebase.messaging.message", payload));
    }

    public static void handleNotificationIntent(Intent intent) {
        com.longbridge.nsh.NshView nsh = viewRef != null ? viewRef.get() : null;
        if (nsh != null) nsh.handleNotificationIntent(intent);
        if (intent == null) return;
        String id = intent.getStringExtra(PRESS_EXTRA);
        String extra = PRESS_EXTRA;
        if (id == null) {
            id = intent.getStringExtra("google.message_id");
            extra = "google.message_id";
        }
        if (id == null) return;
        intent.removeExtra(extra);
        Context context = appContext != null ? appContext.get() : null;
        if (context == null) return;
        JSONObject payload = new JSONObject();
        try {
            payload.put("id", id);
        } catch (Exception e) {
            return;
        }
        main.post(() -> sendOrQueue(context, "firebase.messaging.press", payload));
    }

    private static void sendOrQueue(Context context, String name, JSONObject payload) {
        com.longbridge.nsh.NshView nsh = viewRef != null ? viewRef.get() : null;
        Map<String, Object> body = toMap(payload);
        if (nsh == null || !nsh.send(name, body)) enqueue(context, name, payload);
    }

    private static void drainPending() {
        Context context = appContext != null ? appContext.get() : null;
        if (context == null) return;
        JSONArray pending = readPending(context);
        JSONArray remaining = new JSONArray();
        com.longbridge.nsh.NshView nsh = viewRef != null ? viewRef.get() : null;
        for (int i = 0; pending != null && i < pending.length(); i++) {
            JSONObject event = pending.optJSONObject(i);
            if (event == null) continue;
            String name = event.optString("name");
            JSONObject payload = event.optJSONObject("payload");
            if (payload == null) continue;
            boolean delivered = nsh != null && nsh.send(name, toMap(payload));
            if (!delivered) remaining.put(event);
        }
        if (remaining.length() != (pending == null ? 0 : pending.length())) {
            prefs(context).edit().putString(PREF_PENDING, remaining.toString()).apply();
        }
    }

    private static void enqueue(Context context, String name, JSONObject payload) {
        try {
            JSONArray pending = readPending(context);
            if (name.equals("firebase.messaging.tokenRefreshed")) {
                JSONArray filtered = new JSONArray();
                for (int i = 0; i < pending.length(); i++) {
                    JSONObject existing = pending.optJSONObject(i);
                    if (existing != null && !name.equals(existing.optString("name"))) filtered.put(existing);
                }
                pending = filtered;
            }
            JSONObject event = new JSONObject();
            event.put("name", name);
            event.put("payload", payload);
            pending.put(event);
            while (pending.length() > PENDING_MAX) pending.remove(0);
            prefs(context).edit().putString(PREF_PENDING, pending.toString()).apply();
            report("queued " + name + " (" + pending.length() + " pending)");
        } catch (Exception e) {
            Log.w(TAG, "cannot queue the event", e);
        }
    }

    private static JSONArray readPending(Context context) {
        String raw = prefs(context).getString(PREF_PENDING, null);
        try {
            return raw == null ? new JSONArray() : new JSONArray(raw);
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    private static Map<String, Object> toMap(JSONObject object) {
        Map<String, Object> out = new HashMap<>();
        for (Iterator<String> it = object.keys(); it.hasNext(); ) {
            String key = it.next();
            Object value = object.opt(key);
            out.put(key, value == JSONObject.NULL ? null : value);
        }
        return out;
    }

    private static String permission(Context context) {
        if (Build.VERSION.SDK_INT >= 33
                && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            boolean asked = prefs(context).getBoolean(PREF_ASKED, false);
            return asked || !declared(context) ? "denied" : "default";
        }
        return manager(context).areNotificationsEnabled() ? "granted" : "denied";
    }

    private static boolean declared(Context context) {
        try {
            String[] permissions = context.getPackageManager()
                    .getPackageInfo(context.getPackageName(), PackageManager.GET_PERMISSIONS).requestedPermissions;
            if (permissions != null) {
                for (String permission : permissions) {
                    if (Manifest.permission.POST_NOTIFICATIONS.equals(permission)) return true;
                }
            }
        } catch (PackageManager.NameNotFoundException e) {
            Log.w(TAG, "cannot read the app's permissions", e);
        }
        return false;
    }

    private static void requestPermission(Context context, Reply reply) {
        if (!permission(context).equals("default")) {
            reply.resolve(map("permission", permission(context)));
            return;
        }
        Activity activity = activity(viewContext != null ? viewContext.get() : null);
        if (activity == null) {
            reply.reject("firebase.messaging.requestPermission needs an Activity: make the NshView with one as its context");
            return;
        }
        Results results = results(activity);
        results.waiting.add(() -> reply.resolve(map("permission", permission(context))));
        if (results.waiting.size() == 1) {
            results.requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, Results.CODE);
        }
    }

    @SuppressWarnings("deprecation")
    private static Results results(Activity activity) {
        android.app.FragmentManager fragments = activity.getFragmentManager();
        Results results = (Results) fragments.findFragmentByTag("dev.nsh.firebase.Results");
        if (results == null) {
            results = new Results();
            fragments.beginTransaction().add(results, "dev.nsh.firebase.Results").commitNowAllowingStateLoss();
        }
        return results;
    }

    @SuppressWarnings("deprecation")
    public static final class Results extends android.app.Fragment {
        static final int CODE = 0x4f10;
        final java.util.List<Runnable> waiting = new java.util.ArrayList<>();

        @Override
        public void onCreate(Bundle state) {
            super.onCreate(state);
            setRetainInstance(true);
        }

        @Override
        public void onRequestPermissionsResult(int code, String[] permissions, int[] answers) {
            if (code != CODE) {
                super.onRequestPermissionsResult(code, permissions, answers);
                return;
            }
            if (answers.length > 0 && getActivity() != null) {
                prefs(getActivity()).edit().putBoolean(PREF_ASKED, true).apply();
            }
            java.util.List<Runnable> answered = new java.util.ArrayList<>(waiting);
            waiting.clear();
            for (Runnable r : answered) r.run();
        }
    }

    @SuppressWarnings("deprecation")
    private static boolean show(Context context, String id, String title, String body, boolean silent) {
        if (!permission(context).equals("granted")) return false;
        NotificationManager manager = manager(context);
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            ensureChannel(context);
            builder = new Notification.Builder(context, CHANNEL);
        } else {
            builder = new Notification.Builder(context);
            builder.setPriority(Notification.PRIORITY_HIGH);
            builder.setDefaults(silent ? Notification.DEFAULT_LIGHTS : Notification.DEFAULT_ALL);
        }
        if (silent && Build.VERSION.SDK_INT >= 26) {
            builder.setGroup(SILENT_GROUP).setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY);
        }
        int icon = context.getApplicationInfo().icon;
        builder.setSmallIcon(icon != 0 ? icon : android.R.drawable.ic_dialog_info)
                .setContentTitle(title)
                .setAutoCancel(true)
                .setShowWhen(true);
        if (body != null && !body.isEmpty()) builder.setContentText(body);
        int badge = prefs(context).getInt(PREF_BADGE, 0);
        if (badge > 0) builder.setNumber(badge);
        Intent launch = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        if (launch != null) {
            launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
            launch.putExtra(PRESS_EXTRA, id);
            builder.setContentIntent(PendingIntent.getActivity(context, id.hashCode(), launch,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        }
        try {
            manager.notify(id, NOTIFICATION_ID, builder.build());
            report("show " + id);
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "cannot show a notification", e);
            return false;
        }
    }

    private static Bundle bundle(Object value) {
        Bundle out = new Bundle();
        if (!(value instanceof Map)) return out;
        for (Map.Entry<?, ?> entry : ((Map<?, ?>) value).entrySet()) {
            String key = String.valueOf(entry.getKey());
            Object v = entry.getValue();
            if (v instanceof String) out.putString(key, (String) v);
            else if (v instanceof Number) out.putDouble(key, ((Number) v).doubleValue());
            else if (v instanceof Boolean) out.putBoolean(key, (Boolean) v);
            else if (v != null) out.putString(key, String.valueOf(v));
        }
        return out;
    }

    private static NotificationManager manager(Context context) {
        return (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
    }

    private static SharedPreferences prefs(Context context) {
        return context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    private static Activity activity(Context context) {
        while (context instanceof ContextWrapper) {
            if (context instanceof Activity) return (Activity) context;
            context = ((ContextWrapper) context).getBaseContext();
        }
        return null;
    }

    private static String str(Map<?, ?> args, String key) { return str(args, key, ""); }

    private static String str(Map<?, ?> args, String key, String fallback) {
        Object value = args == null ? null : args.get(key);
        return value instanceof String ? (String) value : fallback;
    }

    private static boolean bool(Map<?, ?> args, String key) {
        Object value = args == null ? null : args.get(key);
        return value instanceof Boolean ? (Boolean) value : false;
    }

    private static long number(Map<?, ?> args, String key) {
        Object value = args == null ? null : args.get(key);
        return value instanceof Number ? ((Number) value).longValue() : 0;
    }

    private static Map<String, Object> map(String key, Object value) {
        Map<String, Object> out = new HashMap<>();
        out.put(key, value);
        return out;
    }
}
