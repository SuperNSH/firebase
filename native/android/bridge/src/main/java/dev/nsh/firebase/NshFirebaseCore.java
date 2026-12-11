package dev.nsh.firebase;

import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.installations.FirebaseInstallations;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class NshFirebaseCore {
    private NshFirebaseCore() {}

    static boolean isConfigured(Context context) {
        return !FirebaseApp.getApps(context).isEmpty();
    }

    static boolean requireApp(Context context, NshFirebaseReply reply) {
        if (isConfigured(context)) return true;
        reply.fail("core/not-configured", "call initializeApp first");
        return false;
    }

    static void capabilities(Context context, NshFirebaseReply reply) throws JSONException {
        JSONObject value = new JSONObject();
        value.put("protocol", 2);
        value.put("platform", "android");
        value.put("products", NshFirebaseBridge.productList());
        value.put("features", new JSONArray());
        value.put("configured", isConfigured(context));
        value.put("applicationId", context.getPackageName());
        reply.resolve(value);
    }

    static void configure(Context context, JSONObject args, NshFirebaseReply reply) throws JSONException {
        JSONObject given = args.optJSONObject("options");
        String appId = given == null ? null : text(given, "appId");
        String apiKey = given == null ? null : text(given, "apiKey");
        String projectId = given == null ? null : text(given, "projectId");
        if (appId == null || apiKey == null || projectId == null) {
            reply.fail("core/invalid-argument", "configure needs apiKey, appId and projectId");
            return;
        }
        if (isConfigured(context)) {
            FirebaseOptions current = FirebaseApp.getInstance().getOptions();
            if (!appId.equals(current.getApplicationId())
                    || !apiKey.equals(current.getApiKey())
                    || !projectId.equals(current.getProjectId())) {
                reply.fail("core/config-mismatch", "Firebase is already configured for another app");
                return;
            }
        } else {
            FirebaseOptions options = new FirebaseOptions.Builder()
                    .setApplicationId(appId)
                    .setApiKey(apiKey)
                    .setProjectId(projectId)
                    .setGcmSenderId(text(given, "messagingSenderId"))
                    .setStorageBucket(text(given, "storageBucket"))
                    .setDatabaseUrl(text(given, "databaseURL"))
                    .build();
            FirebaseApp.initializeApp(context, options);
        }
        reply.resolve(new JSONObject().put("configured", true));
    }

    static void installationId(Context context, NshFirebaseReply reply) {
        if (!requireApp(context, reply)) return;
        FirebaseInstallations.getInstance().getId().addOnCompleteListener(task -> {
            try {
                if (task.isSuccessful()) {
                    reply.resolve(new JSONObject().put("id", task.getResult()));
                } else {
                    reply.fail(task.getException());
                }
            } catch (Throwable error) {
                reply.fail(error);
            }
        });
    }

    private static String text(JSONObject object, String key) {
        String value = object.optString(key, "");
        return value.isEmpty() ? null : value;
    }
}
