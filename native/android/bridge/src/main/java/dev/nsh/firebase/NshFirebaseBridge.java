package dev.nsh.firebase;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

public final class NshFirebaseBridge {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private NshFirebaseBridge() {}

    static native void complete(long id, boolean ok, String json);

    static native void emit(String name, String json);

    public static String products() {
        return String.join(",", NshFirebaseHandlers.products());
    }

    public static String features() {
        return String.join(",", NshFirebaseHandlers.features());
    }

    static JSONArray productList() {
        return new JSONArray(NshFirebaseHandlers.products());
    }

    static JSONArray featureList() {
        return new JSONArray(NshFirebaseHandlers.features());
    }

    public static void call(Context context, long id, String name, String json) {
        MAIN.post(() -> {
            NshFirebaseEvents.flush();
            NshFirebaseReply reply =
                    new NshFirebaseReply((ok, value) -> complete(id, ok, value.toString()));
            try {
                NshFirebaseHandlers.run(context, name, new JSONObject(json), reply);
            } catch (JSONException malformed) {
                reply.fail("core/invalid-argument", name + " takes a JSON object");
            }
        });
    }
}
