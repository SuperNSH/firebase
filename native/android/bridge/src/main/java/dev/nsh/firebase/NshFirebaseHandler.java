package dev.nsh.firebase;

import android.content.Context;

import org.json.JSONObject;

public interface NshFirebaseHandler {
    void handle(Context context, JSONObject args, NshFirebaseReply reply) throws Exception;
}
