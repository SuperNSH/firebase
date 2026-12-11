package dev.nsh.firebase;

import android.content.Context;

import com.google.firebase.analytics.FirebaseAnalytics;

import org.json.JSONObject;

final class NshFirebaseAnalyticsCalls {
    private NshFirebaseAnalyticsCalls() {}

    static void appInstanceId(Context context, NshFirebaseReply reply) {
        if (!NshFirebaseCore.requireApp(context, reply)) return;
        FirebaseAnalytics.getInstance(context).getAppInstanceId().addOnCompleteListener(task -> {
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
}
