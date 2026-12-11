package dev.nsh.firebase.pnv;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONException;
import org.json.JSONObject;

public final class PhoneNumberVerificationHandlers {
    private PhoneNumberVerificationHandlers() {}

    public static boolean isReady() {
        return true;
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply)
            throws JSONException {
        PhoneNumberVerificationCalls.handle(name, args, reply);
    }
}
