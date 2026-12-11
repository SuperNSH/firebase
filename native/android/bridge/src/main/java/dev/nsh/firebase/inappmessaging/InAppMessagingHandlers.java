package dev.nsh.firebase.inappmessaging;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONObject;

public final class InAppMessagingHandlers {
    private InAppMessagingHandlers() {}

    public static boolean isReady() {
        return false;
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply) {
        reply.fail("core/unavailable", "this build has no In-App Messaging");
    }
}
