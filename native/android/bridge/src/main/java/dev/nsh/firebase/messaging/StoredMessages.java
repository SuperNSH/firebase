package dev.nsh.firebase.messaging;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

final class StoredMessages {
    private static final String PREFERENCES = "dev.nsh.firebase.messages";
    private static final String MESSAGES = "messages";
    private static final String KEPT = "kept";
    private static final int LIMIT = 100;

    private StoredMessages() {}

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE);
    }

    private static JSONArray read(Context context) {
        return read(context, MESSAGES);
    }

    private static JSONArray read(Context context, String key) {
        try {
            return new JSONArray(preferences(context).getString(key, "[]"));
        } catch (JSONException damaged) {
            return new JSONArray();
        }
    }

    private static void write(Context context, JSONArray messages) {
        preferences(context).edit().putString(MESSAGES, messages.toString()).apply();
    }

    static synchronized void add(Context context, JSONObject message) {
        JSONArray messages = read(context);
        messages.put(message);
        while (messages.length() > LIMIT) messages.remove(0);
        write(context, messages);
    }

    static synchronized void keep(Context context, JSONObject message) {
        JSONArray kept = read(context, KEPT);
        kept.put(message);
        while (kept.length() > LIMIT) kept.remove(0);
        preferences(context).edit().putString(KEPT, kept.toString()).commit();
    }

    static synchronized List<JSONObject> takeKept(Context context) {
        JSONArray kept = read(context, KEPT);
        List<JSONObject> messages = new ArrayList<>();
        for (int i = 0; i < kept.length(); i++) {
            JSONObject message = kept.optJSONObject(i);
            if (message != null) messages.add(message);
        }
        if (kept.length() > 0) preferences(context).edit().remove(KEPT).commit();
        return messages;
    }

    static synchronized JSONObject take(Context context, String id) {
        JSONArray messages = read(context);
        for (int i = messages.length() - 1; i >= 0; i--) {
            JSONObject message = messages.optJSONObject(i);
            if (message != null && id.equals(message.optString("messageId"))) {
                messages.remove(i);
                write(context, messages);
                return message;
            }
        }
        return null;
    }
}
