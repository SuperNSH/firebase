package dev.nsh.firebase.messaging;

import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

import com.google.firebase.messaging.RemoteMessage;

import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

public final class NotificationPresses {
    private static final String[] MESSAGE_ID = {"google.message_id", "message_id"};
    private static JSONObject initialMessage;
    private static String launchPress;

    private NotificationPresses() {}

    static JSONObject takeInitialMessage() {
        JSONObject message = initialMessage;
        initialMessage = null;
        return message;
    }

    public static void launchedBy(Context context, Intent intent) {
        if (PushBridge.isAttached()) PushBridge.deliverKept(context);
        if (intent == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return;
        String local = intent.getStringExtra(LocalNotifications.PRESS_EXTRA);
        if (local != null) {
            launchPress = local;
            emit(local, null);
            return;
        }
        String id = messageId(intent);
        if (id != null) initialMessage = message(context, intent, id);
    }

    public static void pressed(Context context, Intent intent) {
        if (intent == null) return;
        String local = intent.getStringExtra(LocalNotifications.PRESS_EXTRA);
        if (local != null) {
            intent.removeExtra(LocalNotifications.PRESS_EXTRA);
            if (!reportedAtLaunch(local)) emit(local, null);
            return;
        }
        String id = messageId(intent);
        if (id == null) return;
        JSONObject message = message(context, intent, id);
        for (String key : MESSAGE_ID) intent.removeExtra(key);
        emit(id, message);
    }

    private static boolean reportedAtLaunch(String id) {
        if (!id.equals(launchPress)) return false;
        launchPress = null;
        return true;
    }

    private static String messageId(Intent intent) {
        for (String key : MESSAGE_ID) {
            String id = intent.getStringExtra(key);
            if (id != null) return id;
        }
        return null;
    }

    private static JSONObject message(Context context, Intent intent, String id) {
        JSONObject stored = StoredMessages.take(context, id);
        if (stored != null) return stored;
        try {
            return RemoteMessages.json(new RemoteMessage(new Bundle(intent.getExtras())));
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        } catch (NoClassDefFoundError missing) {
            return null;
        }
    }

    private static void emit(String id, JSONObject message) {
        try {
            NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_PRESS,
                    new JSONObject().put("id", id).putOpt("message", message));
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }
}
