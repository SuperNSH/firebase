package dev.nsh.firebase;

import android.app.Activity;
import android.app.Application;
import android.os.Bundle;

import dev.nsh.firebase.messaging.NotificationPresses;

import java.lang.ref.WeakReference;

public final class NshFirebaseActivities implements Application.ActivityLifecycleCallbacks {
    private static WeakReference<Activity> current = new WeakReference<>(null);
    private static int started;

    public static Activity current() {
        Activity activity = current.get();
        return activity == null || activity.isFinishing() || activity.isDestroyed() ? null : activity;
    }

    public static void setCurrent(Activity activity) {
        current = new WeakReference<>(activity);
    }

    public static boolean inForeground() {
        return started > 0;
    }

    @Override
    public void onActivityCreated(Activity activity, Bundle state) {
        setCurrent(activity);
        NshFirebaseCore.installMessageDisplay(activity);
        if (state == null) NotificationPresses.launchedBy(activity, activity.getIntent());
    }

    @Override
    public void onActivityStarted(Activity activity) {
        started++;
        setCurrent(activity);
    }

    @Override
    public void onActivityResumed(Activity activity) {
        setCurrent(activity);
    }

    @Override
    public void onActivityPaused(Activity activity) {}

    @Override
    public void onActivityStopped(Activity activity) {
        started--;
    }

    @Override
    public void onActivitySaveInstanceState(Activity activity, Bundle state) {}

    @Override
    public void onActivityDestroyed(Activity activity) {
        if (current.get() == activity) setCurrent(null);
    }
}
