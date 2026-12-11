package dev.nsh.firebase;

import android.app.Activity;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.messaging.RemoteMessage;

import com.longbridge.nsh.NshHostReply;
import com.longbridge.nsh.NshView;

import dev.nsh.firebase.appcheck.AppCheckHandlers;
import dev.nsh.firebase.messaging.LocalNotifications;
import dev.nsh.firebase.messaging.NotificationPresses;
import dev.nsh.firebase.messaging.RemoteMessages;
import dev.nsh.firebase.remoteconfig.RemoteConfigHandlers;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.Set;

public final class NshFirebase {
    private static final String TAG = "NshFirebase";
    private static final String DEBUG_VIEW = "firebase.analytics.setDebugViewEnabled";
    private static final String PREF_PENDING = "pending";
    private static final int PENDING_MAX = 100;

    interface Reply {
        void resolve(Object value);

        void reject(String message);
    }

    private static WeakReference<Context> appContext;
    private static WeakReference<NshView> viewRef;
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static boolean speaksCodes;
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
        connect(context);
        LocalNotifications.ensureChannel(context);
        if (FirebaseApp.getApps(context).isEmpty()) {
            FirebaseOptions options = optionsFromAssets(context);
            if (options == null) {
                report("Firebase is not configured: the app has no google-services.json asset for its package and no Firebase resources");
                return false;
            }
            FirebaseApp.initializeApp(context, options);
            report("FirebaseApp initialized (project " + options.getProjectId() + ")");
        }
        try {
            AppCheckHandlers.useDefault();
        } catch (RuntimeException | LinkageError e) {
            Log.w(TAG, "cannot install the App Check provider: " + e.getClass().getSimpleName());
        }
        return true;
    }

    private static FirebaseOptions optionsFromAssets(Context context) {
        try (InputStream in = context.getAssets().open("google-services.json")) {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n = in.read(buffer); n > 0; n = in.read(buffer)) bytes.write(buffer, 0, n);
            return options(new JSONObject(new String(bytes.toByteArray(), StandardCharsets.UTF_8)),
                    context.getPackageName());
        } catch (Exception e) {
            return null;
        }
    }

    static FirebaseOptions options(JSONObject json, String packageName) throws JSONException {
        JSONObject info = json.getJSONObject("project_info");
        JSONArray clients = json.getJSONArray("client");
        for (int i = 0; i < clients.length(); i++) {
            JSONObject client = clients.getJSONObject(i);
            JSONObject clientInfo = client.getJSONObject("client_info");
            JSONObject android = clientInfo.optJSONObject("android_client_info");
            if (android == null || !packageName.equals(android.optString("package_name"))) continue;
            return new FirebaseOptions.Builder()
                    .setApplicationId(clientInfo.getString("mobilesdk_app_id"))
                    .setApiKey(client.getJSONArray("api_key").getJSONObject(0).getString("current_key"))
                    .setProjectId(info.getString("project_id"))
                    .setGcmSenderId(info.getString("project_number"))
                    .setStorageBucket(info.optString("storage_bucket", null))
                    .setDatabaseUrl(info.optString("firebase_url", null))
                    .build();
        }
        return null;
    }

    public static void register(NshView nsh) {
        viewRef = new WeakReference<>(nsh);
        speaksCodes = false;
        attach(nsh.getContext());
        for (String name : Wire.CALLS) answer(nsh, name);
        for (String name : LegacyData.NAMES) answer(nsh, name);
        answer(nsh, DEBUG_VIEW);
    }

    private static void answer(NshView nsh, String name) {
        nsh.handle(name, (data, reply) -> handle(name, data, reply));
    }

    static void attach(Context context) {
        Activity activity = activity(context);
        if (activity != null) NshFirebaseActivities.setCurrent(activity);
        connect(context);
    }

    private static void connect(Context context) {
        Context app = context.getApplicationContext();
        appContext = new WeakReference<>(app);
        NshFirebaseEvents.setSink((name, payload) -> {
            main.post(() -> sendOrQueue(app, name, payload));
            return true;
        });
    }

    public static void appLoaded() {
        main.post(NshFirebase::drainPending);
    }

    private static void handle(String name, Object data, NshHostReply answer) {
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
        if (name.equals(DEBUG_VIEW)) {
            reply.reject(DEBUG_VIEW + ": an app cannot switch DebugView; run "
                    + "adb shell setprop debug.firebase.analytics.app " + context.getPackageName());
        } else if (Set.of(LegacyData.NAMES).contains(name)) {
            legacyData(context, name, args, reply);
        } else {
            NshFirebaseHandlers.run(context, name, args == null ? new JSONObject() : new JSONObject(args),
                    new NshFirebaseReply((ok, value) -> complete(name, ok, value, reply)));
        }
    }

    private static void legacyData(Context context, String name, Map<?, ?> args, Reply reply) {
        if (FirebaseApp.getApps(context).isEmpty()) {
            reply.reject(name + ": Firebase is not configured; call NshFirebase.init first");
            return;
        }
        try {
            LegacyData.run(name, args, reply);
        } catch (Throwable e) {
            reply.reject(name + " failed: " + e.getClass().getSimpleName());
        }
    }

    private static void complete(String name, boolean ok, JSONObject value, Reply reply) {
        if (ok && name.equals(Wire.CORE_CAPABILITIES)) speaksCodes = true;
        if (!ok) {
            reply.reject(speaksCodes ? "nshfb2:" + value : name + ": " + value.optString("message"));
            return;
        }
        Map<String, Object> result = NshFirebaseJson.toMap(value);
        boolean wrapped = name.equals(Wire.REMOTE_CONFIG_GET_DEFAULTS) && !speaksCodes;
        reply.resolve(wrapped ? Map.of("map", result) : result);
    }

    static String fetchStatusName(int status) {
        return RemoteConfigHandlers.fetchStatusName(status);
    }

    public static void onMessageReceived(Context context, RemoteMessage message) {
        connect(context);
        JSONObject payload;
        try {
            payload = RemoteMessages.json(message);
        } catch (JSONException e) {
            Log.w(TAG, "cannot serialize the message");
            return;
        }
        if (LocalNotifications.showsInForeground(context, true)) {
            main.post(() -> RemoteMessages.showNotification(
                    context, message, LocalNotifications.isSilentInForeground(context)));
        }
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_MESSAGE, payload);
    }

    static void received(Context context, Runnable event) {
        connect(context);
        event.run();
    }

    public static void handleNotificationIntent(Intent intent) {
        NshView nsh = viewRef != null ? viewRef.get() : null;
        if (nsh != null) nsh.handleNotificationIntent(intent);
        Context context = appContext != null ? appContext.get() : null;
        if (context != null) NotificationPresses.pressed(context, intent);
    }

    private static void sendOrQueue(Context context, String name, JSONObject payload) {
        NshView nsh = viewRef != null ? viewRef.get() : null;
        if (nsh == null || !nsh.send(name, NshFirebaseJson.toMap(payload))) enqueue(context, name, payload);
    }

    private static void drainPending() {
        Context context = appContext != null ? appContext.get() : null;
        if (context == null) return;
        JSONArray pending = readPending(context);
        JSONArray remaining = new JSONArray();
        NshView nsh = viewRef != null ? viewRef.get() : null;
        for (int i = 0; pending != null && i < pending.length(); i++) {
            JSONObject event = pending.optJSONObject(i);
            if (event == null) continue;
            String name = event.optString("name");
            JSONObject payload = event.optJSONObject("payload");
            if (payload == null) continue;
            boolean delivered = nsh != null && nsh.send(name, NshFirebaseJson.toMap(payload));
            if (!delivered) remaining.put(event);
        }
        if (remaining.length() != (pending == null ? 0 : pending.length())) {
            prefs(context).edit().putString(PREF_PENDING, remaining.toString()).apply();
        }
    }

    private static void enqueue(Context context, String name, JSONObject payload) {
        try {
            JSONArray pending = readPending(context);
            if (name.equals(Wire.EVENT_MESSAGING_TOKEN_REFRESHED)) {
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

    private static SharedPreferences prefs(Context context) {
        return LocalNotifications.preferences(context);
    }

    private static Activity activity(Context context) {
        while (context instanceof ContextWrapper) {
            if (context instanceof Activity) return (Activity) context;
            context = ((ContextWrapper) context).getBaseContext();
        }
        return null;
    }
}
