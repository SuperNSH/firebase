package dev.nsh.firebase.messaging;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class StoredMessages {
    private static final String PREFERENCES = "dev.nsh.firebase.messages";
    private static final String MESSAGES = "messages";
    private static final int LIMIT = 100;

    private StoredMessages() {}

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE);
    }

    private static JSONArray read(Context context) {
        try {
            return new JSONArray(preferences(context).getString(MESSAGES, "[]"));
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
