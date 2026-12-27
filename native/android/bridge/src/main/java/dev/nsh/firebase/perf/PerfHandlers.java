package dev.nsh.firebase.perf;

import android.app.Activity;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;

import com.google.firebase.perf.FirebasePerformance;
import com.google.firebase.perf.metrics.HttpMetric;
import com.google.firebase.perf.metrics.Trace;

import dev.nsh.firebase.HandlerArguments;
import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseJson;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

public final class PerfHandlers {
    private static final Map<String, Trace> traces = new HashMap<>();
    private static final Map<String, HttpMetric> metrics = new HashMap<>();
    private static final Map<String, ScreenTrace> screens = new HashMap<>();

    private PerfHandlers() {}

    private static FirebasePerformance performance() {
        return FirebasePerformance.getInstance();
    }

    private static <T> String keep(Map<String, T> open, T value) {
        String id = UUID.randomUUID().toString();
        open.put(id, value);
        return id;
    }

    public static void startTrace(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Trace trace = performance().newTrace(new Wire.PerfStartTraceArgs(json).name);
        trace.start();
        reply.resolve(Wire.perfStartTraceReply(keep(traces, trace)));
    }

    public static void stopTrace(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.PerfStopTraceArgs args = new Wire.PerfStopTraceArgs(json);
        Trace trace = traces.remove(args.id);
        if (trace == null) {
            unknown(reply);
            return;
        }
        for (String name : keys(args.metrics)) trace.putMetric(name, args.metrics.getLong(name));
        for (String name : keys(args.attributes)) trace.putAttribute(name, args.attributes.getString(name));
        trace.stop();
        reply.resolve();
    }

    public static void startHttpMetric(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.PerfStartHttpMetricArgs args = new Wire.PerfStartHttpMetricArgs(json);
        HttpMetric metric = performance().newHttpMetric(args.url, args.method);
        metric.start();
        reply.resolve(Wire.perfStartHttpMetricReply(keep(metrics, metric)));
    }

    public static void stopHttpMetric(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.PerfStopHttpMetricArgs args = new Wire.PerfStopHttpMetricArgs(json);
        HttpMetric metric = metrics.remove(args.id);
        if (metric == null) {
            unknown(reply);
            return;
        }
        if (args.responseCode != null) metric.setHttpResponseCode(args.responseCode.intValue());
        if (args.requestBytes != null) metric.setRequestPayloadSize(args.requestBytes);
        if (args.responseBytes != null) metric.setResponsePayloadSize(args.responseBytes);
        if (args.contentType != null) metric.setResponseContentType(args.contentType);
        for (String name : keys(args.attributes)) metric.putAttribute(name, args.attributes.getString(name));
        metric.stop();
        reply.resolve();
    }

    private static Iterable<String> keys(JSONObject object) {
        return () -> (object == null ? new JSONObject() : object).keys();
    }

    public static void setCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        performance().setPerformanceCollectionEnabled(new Wire.PerfSetCollectionEnabledArgs(json).enabled);
        reply.resolve();
    }

    public static void isCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.perfIsCollectionEnabledReply(performance().isPerformanceCollectionEnabled()));
    }

    public static void startScreenTrace(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Activity activity = NshFirebaseActivities.current();
        if (activity == null || !ScreenTrace.isSupported(activity)) {
            reply.fail("core/unavailable", "screen traces need a hardware accelerated Activity and Android 9");
            return;
        }
        ScreenTrace trace = new ScreenTrace(activity, new Wire.PerfStartScreenTraceArgs(json).name);
        reply.resolve(Wire.perfStartScreenTraceReply(keep(screens, trace)));
    }

    public static void stopScreenTrace(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        ScreenTrace trace = screens.remove(new Wire.PerfStopScreenTraceArgs(json).id);
        if (trace == null) {
            unknown(reply);
            return;
        }
        trace.stop();
        reply.resolve();
    }

    private static void unknown(NshFirebaseReply reply) {
        reply.fail("perf/sdk-error", "no open trace or metric has that id");
    }

    public static void recordHttpMetric(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Map<String, Object> args = NshFirebaseJson.toMap(json);
        if (!HandlerArguments.isTimed(args)) {
            reply.resolve(recorded(false));
            return;
        }
        HandlerArguments.HttpMetricArguments event = HandlerArguments.httpMetric(args);
        HttpMetric metric = performance().newHttpMetric(event.url, event.method);
        if (event.status != null) metric.setHttpResponseCode(event.status.intValue());
        if (event.requestBytes != null) metric.setRequestPayloadSize(event.requestBytes.longValue());
        if (event.responseBytes != null) metric.setResponsePayloadSize(event.responseBytes.longValue());
        JSONObject recorded = recorded(true);
        long started = SystemClock.elapsedRealtime();
        metric.start();
        // why: the SDK takes no duration, it only times start to stop.
        new Handler(Looper.getMainLooper()).postDelayed(() -> {
            if (!event.matches(SystemClock.elapsedRealtime() - started)) {
                reply.fail("perf/sdk-error", "the app was too busy to time the metric");
                return;
            }
            metric.stop();
            reply.resolve(recorded);
        }, event.durationMs);
    }

    private static JSONObject recorded(boolean value) throws JSONException {
        return new JSONObject().put("recorded", value);
    }
}
