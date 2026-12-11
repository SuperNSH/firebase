package dev.nsh.firebase;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.concurrent.atomic.AtomicReference;

public final class NshFirebaseReply {
    public interface Sink {
        void complete(boolean ok, JSONObject value);
    }

    private final AtomicReference<Sink> sink;

    public NshFirebaseReply(Sink sink) {
        this.sink = new AtomicReference<>(sink);
    }

    public void resolve() {
        resolve(new JSONObject());
    }

    public void resolve(JSONObject value) {
        complete(true, value);
    }

    public void fail(String code, String message) {
        fail(code, message, null);
    }

    public void fail(String code, Throwable error) {
        if (error instanceof NshFirebaseException) {
            fail(((NshFirebaseException) error).code, error.getMessage());
            return;
        }
        String nativeCode = nativeCode(error);
        fail(code, "the Firebase SDK failed: " + nativeCode, nativeCode);
    }

    private void fail(String code, String message, String nativeCode) {
        try {
            JSONObject failure = new JSONObject().put("code", code).put("message", message);
            if (nativeCode != null) failure.put("details", new JSONObject().put("nativeCode", nativeCode));
            complete(false, failure);
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }

    private void complete(boolean ok, JSONObject value) {
        Sink waiting = sink.getAndSet(null);
        if (waiting != null) waiting.complete(ok, value);
    }

    private static String nativeCode(Throwable error) {
        if (error == null) return "unknown";
        Throwable root = error;
        while (root.getCause() != null && root.getCause() != root) root = root.getCause();
        String message = root.getMessage();
        if (message != null && message.matches("[A-Z][A-Z0-9_]{2,63}")) return message;
        return root.getClass().getSimpleName();
    }
}
