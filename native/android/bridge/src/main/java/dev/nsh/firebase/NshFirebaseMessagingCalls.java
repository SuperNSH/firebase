package dev.nsh.firebase;

import android.Manifest;
import android.app.NotificationManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;

import org.json.JSONException;
import org.json.JSONObject;

final class NshFirebaseMessagingCalls {
    private static final String PREFS = "dev.nsh.firebase.messaging";
    private static final String PREF_ASKED = "asked";

    private NshFirebaseMessagingCalls() {}

    static void permission(Context context, NshFirebaseReply reply) throws JSONException {
        reply.resolve(new JSONObject().put("permission", permission(context)));
    }

    private static String permission(Context context) {
        if (Build.VERSION.SDK_INT >= 33
                && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                        != PackageManager.PERMISSION_GRANTED) {
            boolean asked = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                    .getBoolean(PREF_ASKED, false);
            return asked ? "denied" : "default";
        }
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        return manager.areNotificationsEnabled() ? "granted" : "denied";
    }
}
