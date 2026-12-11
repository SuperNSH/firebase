package dev.nsh.firebase;

import org.json.JSONObject;

import java.util.ArrayDeque;
import java.util.Deque;

public final class NshFirebaseEvents {
    public interface Sink {
        boolean send(String name, JSONObject payload);
    }

    private static final class Event {
        final String name;
        final JSONObject payload;

        Event(String name, JSONObject payload) {
            this.name = name;
            this.payload = payload;
        }
    }

    private static final int LIMIT = 100;
    private static final Deque<Event> waiting = new ArrayDeque<>();
    private static Sink sink = NshFirebaseEvents::toNative;

    private NshFirebaseEvents() {}

    public static synchronized void setSink(Sink value) {
        sink = value;
        flush();
    }

    public static synchronized void emit(String name, JSONObject payload) {
        flush();
        if (waiting.isEmpty() && sink.send(name, payload)) return;
        if (name.equals(Wire.EVENT_MESSAGING_TOKEN_REFRESHED)) {
            waiting.removeIf(event -> event.name.equals(name));
        }
        waiting.add(new Event(name, payload));
        if (waiting.size() > LIMIT) waiting.remove();
    }

    static synchronized void flush() {
        while (!waiting.isEmpty()) {
            Event event = waiting.peek();
            if (!sink.send(event.name, event.payload)) return;
            waiting.remove();
        }
    }

    private static boolean toNative(String name, JSONObject payload) {
        try {
            NshFirebaseBridge.emit(name, payload.toString());
            return true;
        } catch (UnsatisfiedLinkError notLoaded) {
            return false;
        }
    }
}
