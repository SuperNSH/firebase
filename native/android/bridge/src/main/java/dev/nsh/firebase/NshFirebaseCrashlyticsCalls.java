package dev.nsh.firebase;

import android.content.Context;

import com.google.firebase.crashlytics.FirebaseCrashlytics;

import org.json.JSONException;
import org.json.JSONObject;

final class NshFirebaseCrashlyticsCalls {
    private NshFirebaseCrashlyticsCalls() {}

    static void didCrashDuringPreviousExecution(Context context, NshFirebaseReply reply) throws JSONException {
        if (!NshFirebaseCore.requireApp(context, reply)) return;
        boolean crashed = FirebaseCrashlytics.getInstance().didCrashOnPreviousExecution();
        reply.resolve(new JSONObject().put("crashed", crashed));
    }
}
