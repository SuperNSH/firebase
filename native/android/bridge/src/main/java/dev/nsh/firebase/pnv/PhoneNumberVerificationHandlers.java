package dev.nsh.firebase.pnv;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONObject;

public final class PhoneNumberVerificationHandlers {
    private PhoneNumberVerificationHandlers() {}

    public static boolean isReady() {
        return false;
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply) {
        reply.fail("core/unavailable", "this build has no phone number verification");
    }
}
