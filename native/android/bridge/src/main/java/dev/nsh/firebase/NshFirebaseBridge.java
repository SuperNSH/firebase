package dev.nsh.firebase;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class NshFirebaseBridge {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final String CORE_CLASS = "com.google.firebase.FirebaseApp";
    private static final Map<String, String> SDK_CLASSES = new LinkedHashMap<>();

    static {
        SDK_CLASSES.put("installations", "com.google.firebase.installations.FirebaseInstallations");
        SDK_CLASSES.put("analytics", "com.google.firebase.analytics.FirebaseAnalytics");
        SDK_CLASSES.put("crashlytics", "com.google.firebase.crashlytics.FirebaseCrashlytics");
        SDK_CLASSES.put("messaging", "com.google.firebase.messaging.FirebaseMessaging");
    }

    private NshFirebaseBridge() {}

    static native void complete(long id, boolean ok, String json);

    static native void emit(String name, String json);

    public static String products() {
        return String.join(",", linkedProducts());
    }

    static JSONArray productList() {
        return new JSONArray(linkedProducts());
    }

    private static List<String> linkedProducts() {
        List<String> names = new ArrayList<>();
        for (Map.Entry<String, String> product : SDK_CLASSES.entrySet()) {
            if (isPresent(product.getValue())) names.add(product.getKey());
        }
        return names;
    }

    private static boolean isLinked(String call) {
        String[] parts = call.split("\\.");
        String area = parts.length > 1 ? parts[1] : "";
        String sdkClass = area.equals("core") ? CORE_CLASS : SDK_CLASSES.get(area);
        return sdkClass == null || isPresent(sdkClass);
    }

    private static boolean isPresent(String sdkClass) {
        try {
            Class.forName(sdkClass, false, NshFirebaseBridge.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException | LinkageError missing) {
            return false;
        }
    }

    public static void call(Context context, long id, String name, String json) {
        MAIN.post(() -> {
            NshFirebaseReply reply = new NshFirebaseReply(id);
            try {
                dispatch(context, name, new JSONObject(json), reply);
            } catch (JSONException malformed) {
                reply.fail("core/invalid-argument", name + " takes a JSON object");
            } catch (NoClassDefFoundError missing) {
                reply.fail("core/unavailable", "the app carries no Firebase SDK for " + name);
            } catch (Throwable error) {
                reply.fail(error);
            }
        });
    }

    private static void dispatch(Context context, String name, JSONObject args, NshFirebaseReply reply)
            throws JSONException {
        if (!isLinked(name)) {
            reply.fail("core/unavailable", "the app carries no Firebase SDK for " + name);
            return;
        }
        switch (name) {
            case "firebase.core.capabilities":
                NshFirebaseCore.capabilities(context, reply);
                break;
            case "firebase.core.configure":
                NshFirebaseCore.configure(context, args, reply);
                break;
            case "firebase.installations.getId":
                NshFirebaseCore.installationId(context, reply);
                break;
            case "firebase.analytics.appInstanceId":
                NshFirebaseAnalyticsCalls.appInstanceId(context, reply);
                break;
            case "firebase.crashlytics.didCrashDuringPreviousExecution":
                NshFirebaseCrashlyticsCalls.didCrashDuringPreviousExecution(context, reply);
                break;
            case "firebase.messaging.permission":
                NshFirebaseMessagingCalls.permission(context, reply);
                break;
            default:
                reply.fail("core/unavailable", "no native handler for " + name);
        }
    }
}
