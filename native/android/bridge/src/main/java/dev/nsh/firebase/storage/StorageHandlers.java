package dev.nsh.firebase.storage;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseReply;

import org.json.JSONObject;

import java.util.Collections;
import java.util.List;

public final class StorageHandlers {
    private StorageHandlers() {}

    public static List<String> features() {
        return Collections.emptyList();
    }

    public static void copyUri(Context context, JSONObject args, NshFirebaseReply reply) {
        reply.fail("core/unavailable", "this build has no native file access");
    }
}
