package dev.nsh.firebase.messaging;

import android.content.Context;
import android.content.Intent;

import com.google.firebase.messaging.FirebaseMessaging;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Iterator;
import java.util.Map;
import java.util.UUID;

public final class PushBridge {
    private static volatile Context application;

    private PushBridge() {}

    static native void provideToken(String token);

    static native void provideFailure(String reason);

    static native void provideNotification(String id, String payload);

    static native void provideBackground(String id, String payload);

    public static void attach(Context context) {
        application = context.getApplicationContext();
        deliverKept(application);
    }

    static boolean isAttached() {
        return application != null;
    }

    static boolean isLive() {
        return isAttached() && NshFirebaseActivities.current() != null;
    }

    static void deliverKept(Context context) {
        for (JSONObject message : StoredMessages.takeKept(context)) {
            try {
                NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_BACKGROUND_MESSAGE,
                        new JSONObject().put("id", UUID.randomUUID().toString()).put("message", message));
            } catch (JSONException impossible) {
                throw new AssertionError(impossible);
            }
        }
    }

    public static void register() {
        FirebaseMessaging messaging;
        try {
            messaging = FirebaseMessaging.getInstance();
        } catch (IllegalStateException notConfigured) {
            fail("core/not-configured");
            return;
        }
        messaging.getToken().addOnCompleteListener(task -> {
            String token = task.isSuccessful() ? task.getResult() : null;
            if (token == null || token.isEmpty()) {
                fail("messaging/token-failed");
            } else {
                tokenRefreshed(token);
            }
        });
    }

    static void tokenRefreshed(String token) {
        if (!isAttached() || token == null || token.isEmpty()) return;
        try {
            provideToken(token);
        } catch (UnsatisfiedLinkError unbound) {
            return;
        }
    }

    private static void fail(String reason) {
        try {
            provideFailure(reason);
        } catch (UnsatisfiedLinkError unbound) {
            return;
        }
    }

    static void notification(String id, Map<String, String> data) {
        if (!isAttached()) return;
        try {
            provideNotification(id, new JSONObject(data).toString());
        } catch (UnsatisfiedLinkError unbound) {
            return;
        }
    }

    static boolean background(String id, Map<String, String> data) {
        if (!isAttached()) return false;
        try {
            provideBackground(id, new JSONObject(data).toString());
            return true;
        } catch (UnsatisfiedLinkError unbound) {
            return false;
        }
    }

    public static void finished(String id) {
        BackgroundWork.finished(id);
    }

    public static void pressed(String extras) {
        Context context = application;
        if (context == null) return;
        Intent intent = new Intent();
        try {
            JSONObject json = new JSONObject(extras);
            for (Iterator<String> keys = json.keys(); keys.hasNext(); ) {
                String key = keys.next();
                Object value = json.get(key);
                if (value != JSONObject.NULL) intent.putExtra(key, String.valueOf(value));
            }
        } catch (JSONException malformed) {
            return;
        }
        NotificationPresses.pressed(context, intent);
    }
}
