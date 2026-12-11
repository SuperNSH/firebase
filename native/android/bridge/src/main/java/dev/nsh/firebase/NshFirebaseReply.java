package dev.nsh.firebase;

import org.json.JSONException;
import org.json.JSONObject;

final class NshFirebaseReply {
    private final long id;

    NshFirebaseReply(long id) {
        this.id = id;
    }

    void resolve(JSONObject value) {
        NshFirebaseBridge.complete(id, true, value.toString());
    }

    void fail(Throwable error) {
        fail("core/host-error", "the Firebase SDK failed: "
                + (error == null ? "unknown" : error.getClass().getSimpleName()));
    }

    void fail(String code, String message) {
        JSONObject failure = new JSONObject();
        try {
            failure.put("code", code);
            failure.put("message", message);
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
        NshFirebaseBridge.complete(id, false, failure.toString());
    }
}
