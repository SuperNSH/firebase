package dev.nsh.firebase.analytics;

import android.content.Context;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;

import com.google.firebase.analytics.FirebaseAnalytics;

import dev.nsh.firebase.HandlerArguments;
import dev.nsh.firebase.NshFirebaseJson;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

public final class AnalyticsHandlers {
    private static final long SESSION_ID_LIMIT_MS = 20_000;

    private AnalyticsHandlers() {}

    private static FirebaseAnalytics analytics(Context context) {
        return FirebaseAnalytics.getInstance(context);
    }

    public static void logEvent(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        analytics(context).logEvent(json.getString("name"), bundle(object(json, "params")));
        reply.resolve();
    }

    public static void setUserId(Context context, JSONObject json, NshFirebaseReply reply) {
        analytics(context).setUserId(HandlerArguments.userId(NshFirebaseJson.toMap(json)));
        reply.resolve();
    }

    public static void setUserProperty(Context context, JSONObject json, NshFirebaseReply reply) {
        Map<String, Object> args = NshFirebaseJson.toMap(json);
        analytics(context).setUserProperty(
                HandlerArguments.userPropertyName(args), HandlerArguments.userPropertyValue(args));
        reply.resolve();
    }

    public static void logScreenView(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Map<String, Object> args = NshFirebaseJson.toMap(json);
        Bundle params = bundle(object(json, "params"));
        params.putString(FirebaseAnalytics.Param.SCREEN_NAME, HandlerArguments.screenName(args));
        String screenClass = HandlerArguments.screenClass(args);
        if (screenClass != null) params.putString(FirebaseAnalytics.Param.SCREEN_CLASS, screenClass);
        analytics(context).logEvent(FirebaseAnalytics.Event.SCREEN_VIEW, params);
        reply.resolve();
    }

    public static void setConsent(Context context, JSONObject json, NshFirebaseReply reply) {
        analytics(context).setConsent(HandlerArguments.consent(NshFirebaseJson.toMap(json)));
        reply.resolve();
    }

    public static void setCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        analytics(context).setAnalyticsCollectionEnabled(
                new Wire.AnalyticsSetCollectionEnabledArgs(json).enabled);
        reply.resolve();
    }

    public static void setSessionTimeout(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        analytics(context).setSessionTimeoutDuration(new Wire.AnalyticsSetSessionTimeoutArgs(json).ms);
        reply.resolve();
    }

    public static void resetData(Context context, JSONObject json, NshFirebaseReply reply) {
        analytics(context).resetAnalyticsData();
        reply.resolve();
    }

    public static void setDefaultEventParameters(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        JSONObject params = object(json, "params");
        analytics(context).setDefaultEventParameters(params == null ? null : bundle(params));
        reply.resolve();
    }

    public static void appInstanceId(Context context, JSONObject json, NshFirebaseReply reply) {
        NshFirebaseTasks.answer(analytics(context).getAppInstanceId(), reply, error -> "core/host-error",
                Wire::analyticsAppInstanceIdReply);
    }

    public static void sessionId(Context context, JSONObject json, NshFirebaseReply reply) {
        Handler timer = new Handler(Looper.getMainLooper());
        // why: the SDK's task never ends when no session has started.
        timer.postDelayed(reply::resolve, SESSION_ID_LIMIT_MS);
        NshFirebaseTasks.answer(analytics(context).getSessionId(), reply, error -> "core/host-error",
                id -> Wire.analyticsSessionIdReply(id == null ? null : String.valueOf(id)));
    }

    private static JSONObject object(JSONObject json, String key) throws JSONException {
        return json.isNull(key) ? null : json.getJSONObject(key);
    }

    public static Bundle bundle(JSONObject params) {
        Bundle bundle = new Bundle();
        if (params == null) return bundle;
        for (Iterator<String> keys = params.keys(); keys.hasNext(); ) {
            String key = keys.next();
            put(bundle, key, params.opt(key));
        }
        return bundle;
    }

    private static void put(Bundle bundle, String key, Object value) {
        Object scalar = NshFirebaseJson.wholeNumber(value);
        if (scalar instanceof Long) {
            bundle.putLong(key, (Long) scalar);
        } else if (scalar instanceof Number) {
            bundle.putDouble(key, ((Number) scalar).doubleValue());
        } else if (scalar instanceof Boolean) {
            bundle.putLong(key, (Boolean) scalar ? 1 : 0);
        } else if (scalar instanceof JSONArray) {
            bundle.putParcelableArray(key, bundles((JSONArray) scalar));
        } else if (scalar instanceof JSONObject) {
            bundle.putBundle(key, bundle((JSONObject) scalar));
        } else if (scalar != null && scalar != JSONObject.NULL) {
            bundle.putString(key, String.valueOf(scalar));
        }
    }

    private static Bundle[] bundles(JSONArray array) {
        List<Bundle> bundles = new ArrayList<>();
        for (int i = 0; i < array.length(); i++) {
            JSONObject item = array.optJSONObject(i);
            if (item != null) bundles.add(bundle(item));
        }
        return bundles.toArray(new Bundle[0]);
    }
}
