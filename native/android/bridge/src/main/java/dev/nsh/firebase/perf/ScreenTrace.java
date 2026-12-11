package dev.nsh.firebase.perf;

import android.app.Activity;
import android.os.Build;
import android.util.SparseIntArray;
import android.view.WindowManager;

import androidx.core.app.FrameMetricsAggregator;

import com.google.firebase.perf.FirebasePerformance;
import com.google.firebase.perf.metrics.Trace;
import com.google.firebase.perf.util.Constants;

final class ScreenTrace {
    private final FrameMetricsAggregator frames = new FrameMetricsAggregator();
    private final Trace trace;

    ScreenTrace(Activity activity, String name) {
        trace = FirebasePerformance.getInstance().newTrace(Constants.SCREEN_TRACE_PREFIX + name);
        frames.add(activity);
        trace.start();
    }

    static boolean isSupported(Activity activity) {
        return Build.VERSION.SDK_INT >= 28
                && activity.getWindow() != null
                && (activity.getWindow().getAttributes().flags
                        & WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED) != 0;
    }

    void stop() {
        SparseIntArray[] collected = frames.reset();
        SparseIntArray times = collected == null ? null : collected[FrameMetricsAggregator.TOTAL_INDEX];
        int total = 0;
        int slow = 0;
        int frozen = 0;
        for (int i = 0; times != null && i < times.size(); i++) {
            int count = times.valueAt(i);
            total += count;
            if (times.keyAt(i) > Constants.FROZEN_FRAME_TIME) frozen += count;
            if (times.keyAt(i) > Constants.SLOW_FRAME_TIME) slow += count;
        }
        if (total > 0) trace.putMetric(Constants.CounterNames.FRAMES_TOTAL.toString(), total);
        if (slow > 0) trace.putMetric(Constants.CounterNames.FRAMES_SLOW.toString(), slow);
        if (frozen > 0) trace.putMetric(Constants.CounterNames.FRAMES_FROZEN.toString(), frozen);
        trace.stop();
    }
}
