package dev.nsh.firebase.crashlytics;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import com.google.firebase.crashlytics.FirebaseCrashlytics;
import com.google.firebase.crashlytics.NshFirebaseFatalError;

import dev.nsh.firebase.NshFirebaseJson;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

public final class CrashlyticsHandlers {
    private static final long CRASH_DELAY_MS = 50;
    private static final Pattern PLACE = Pattern.compile("^(.*?):(\\d+)(?::\\d+)?$");

    public static final class RecordedError extends Exception {
        RecordedError(String message) {
            super(message);
        }
    }

    public static final class TestCrash extends RuntimeException {
        TestCrash() {
            super("a test crash from nsh-firebase");
        }
    }

    private CrashlyticsHandlers() {}

    private static FirebaseCrashlytics crashlytics() {
        return FirebaseCrashlytics.getInstance();
    }

    public static void log(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        crashlytics().log(new Wire.CrashlyticsLogArgs(json).message);
        reply.resolve();
    }

    public static void setUserId(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        crashlytics().setUserId(new Wire.CrashlyticsSetUserIdArgs(json).id);
        reply.resolve();
    }

    public static void setCustomKey(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String key = json.getString("key");
        Object value = NshFirebaseJson.wholeNumber(json.opt("value"));
        if (value instanceof Boolean) {
            crashlytics().setCustomKey(key, (boolean) value);
        } else if (value instanceof Long) {
            crashlytics().setCustomKey(key, (long) value);
        } else if (value instanceof Number) {
            crashlytics().setCustomKey(key, ((Number) value).doubleValue());
        } else {
            crashlytics().setCustomKey(key, value == null || value == JSONObject.NULL ? "" : String.valueOf(value));
        }
        reply.resolve();
    }

    public static void sendUnsentReports(Context context, JSONObject json, NshFirebaseReply reply) {
        crashlytics().sendUnsentReports();
        reply.resolve();
    }

    public static void deleteUnsentReports(Context context, JSONObject json, NshFirebaseReply reply) {
        crashlytics().deleteUnsentReports();
        reply.resolve();
    }

    public static void checkForUnsentReports(Context context, JSONObject json, NshFirebaseReply reply) {
        NshFirebaseTasks.answer(crashlytics().checkForUnsentReports(), reply, error -> "crashlytics/sdk-error",
                unsent -> Wire.crashlyticsCheckForUnsentReportsReply(Boolean.TRUE.equals(unsent)));
    }

    public static void didCrashDuringPreviousExecution(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.crashlyticsDidCrashDuringPreviousExecutionReply(
                crashlytics().didCrashOnPreviousExecution()));
    }

    public static void setCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        crashlytics().setCrashlyticsCollectionEnabled(new Wire.CrashlyticsSetCollectionEnabledArgs(json).enabled);
        reply.resolve();
    }

    public static void isCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.crashlyticsIsCollectionEnabledReply(crashlytics().isCrashlyticsCollectionEnabled()));
    }

    public static void crash(Context context, JSONObject json, NshFirebaseReply reply) {
        reply.resolve();
        new Handler(Looper.getMainLooper()).postDelayed(() -> {
            throw new TestCrash();
        }, CRASH_DELAY_MS);
    }

    public static void recordError(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.CrashlyticsRecordErrorArgs args = new Wire.CrashlyticsRecordErrorArgs(json);
        RecordedError error = new RecordedError(message(args));
        error.setStackTrace(args.frames != null ? frames(args.frames) : frames(args.stack));
        for (int i = 0; args.information != null && i < args.information.length(); i++) {
            crashlytics().log(args.information.getString(i));
        }
        if (Boolean.TRUE.equals(args.fatal)) NshFirebaseFatalError.record(error);
        else crashlytics().recordException(error);
        reply.resolve();
    }

    private static String message(Wire.CrashlyticsRecordErrorArgs args) {
        StringBuilder message = new StringBuilder();
        if (args.code != null) message.append('[').append(NshFirebaseJson.wholeNumber(args.code)).append("] ");
        if (args.name != null && !args.name.isEmpty()) message.append(args.name).append(": ");
        message.append(args.message);
        if (args.reason != null && !args.reason.isEmpty()) message.append(" (").append(args.reason).append(')');
        return message.toString();
    }

    private static StackTraceElement[] frames(JSONArray frames) throws JSONException {
        StackTraceElement[] elements = new StackTraceElement[frames.length()];
        for (int i = 0; i < elements.length; i++) {
            JSONObject frame = frames.getJSONObject(i);
            elements[i] = new StackTraceElement(
                    "", frame.getString("method"), frame.getString("file"), frame.getInt("line"));
        }
        return elements;
    }

    public static StackTraceElement[] frames(String stack) {
        List<StackTraceElement> elements = new ArrayList<>();
        for (String raw : stack == null ? new String[0] : stack.split("\n")) {
            String line = raw.trim();
            if (line.startsWith("at ")) line = line.substring(3).trim();
            if (line.isEmpty()) continue;
            int open = line.lastIndexOf('(');
            int at = line.indexOf('@');
            if (open >= 0 && line.endsWith(")")) {
                elements.add(frame(line.substring(0, open).trim(), line.substring(open + 1, line.length() - 1)));
            } else if (at >= 0) {
                elements.add(frame(line.substring(0, at), line.substring(at + 1)));
            } else if (PLACE.matcher(line).matches()) {
                elements.add(frame("", line));
            } else {
                elements.add(new StackTraceElement("", line, null, -1));
            }
        }
        return elements.toArray(new StackTraceElement[0]);
    }

    private static StackTraceElement frame(String method, String place) {
        Matcher matcher = PLACE.matcher(place);
        String named = method.isEmpty() ? "anonymous" : method;
        if (!matcher.matches()) return new StackTraceElement("", named, place, -1);
        return new StackTraceElement("", named, matcher.group(1), Integer.parseInt(matcher.group(2)));
    }
}
