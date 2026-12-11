package dev.nsh.firebase.messaging;

import com.google.firebase.messaging.SendException;

import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

public final class MessagingEvents {
    private MessagingEvents() {}

    public static void tokenRefreshed(String token) {
        if (token != null && !token.isEmpty()) emit(Wire.EVENT_MESSAGING_TOKEN_REFRESHED, "token", token);
    }

    public static void deletedMessages() {
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_DELETED_MESSAGES, new JSONObject());
    }

    public static void messageSent(String messageId) {
        emit(Wire.EVENT_MESSAGING_MESSAGE_SENT, "messageId", messageId);
    }

    public static void sendError(String messageId, Exception error) {
        emit(Wire.EVENT_MESSAGING_SEND_ERROR, "messageId", messageId, "code", sendErrorCode(error));
    }

    public static void registered(String installationId) {
        emit(Wire.EVENT_MESSAGING_REGISTERED, "token", installationId);
    }

    public static void unregistered() {
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_UNREGISTERED, new JSONObject());
    }

    private static String sendErrorCode(Exception error) {
        if (!(error instanceof SendException)) return "unknown";
        switch (((SendException) error).getErrorCode()) {
            case SendException.ERROR_INVALID_PARAMETERS: return "invalid-parameters";
            case SendException.ERROR_SIZE: return "size-exceeded";
            case SendException.ERROR_TTL_EXCEEDED: return "ttl-exceeded";
            case SendException.ERROR_TOO_MANY_MESSAGES: return "too-many-messages";
            default: return "unknown";
        }
    }

    private static void emit(String name, String... pairs) {
        JSONObject payload = new JSONObject();
        try {
            for (int i = 0; i < pairs.length; i += 2) payload.putOpt(pairs[i], pairs[i + 1]);
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
        NshFirebaseEvents.emit(name, payload);
    }
}
