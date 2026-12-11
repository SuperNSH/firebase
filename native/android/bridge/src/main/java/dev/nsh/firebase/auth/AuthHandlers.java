package dev.nsh.firebase.auth;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONObject;

import java.util.Collections;
import java.util.List;

public final class AuthHandlers {
    private AuthHandlers() {}

    public static List<String> features() {
        return Collections.emptyList();
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply) {
        reply.fail("core/unavailable", "this build has no native sign-in");
    }
}
