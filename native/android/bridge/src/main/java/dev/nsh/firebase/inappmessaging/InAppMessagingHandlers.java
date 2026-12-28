package dev.nsh.firebase.inappmessaging;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONException;
import org.json.JSONObject;

public final class InAppMessagingHandlers {
    private InAppMessagingHandlers() {}

    public static boolean isReady() {
        return true;
    }

    public static void install() {
        InAppMessagingCalls.install();
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply)
            throws JSONException {
        InAppMessagingCalls.handle(name, args, reply);
    }
}
