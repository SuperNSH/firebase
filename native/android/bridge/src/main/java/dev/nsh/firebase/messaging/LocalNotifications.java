package dev.nsh.firebase.messaging;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;

public final class LocalNotifications {
    static final String PRESS_EXTRA = "dev.nsh.firebase.NOTIFICATION";
    private static final String CHANNEL = "dev.nsh.firebase.notifications";
    private static final String PREFERENCES = "dev.nsh.firebase.messaging";
    private static final String BADGE = "badge";
    private static final String FOREGROUND_ALERT = "foregroundAlert";
    private static final String FOREGROUND_SOUND = "foregroundSound";
    private static final String SILENT_GROUP = "dev.nsh.firebase.silent";
    private static final int NOTIFICATION_ID = 1;

    private LocalNotifications() {}

    public static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE);
    }

    static NotificationManager manager(Context context) {
        return (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
    }

    public static void ensureChannel(Context context) {
        NotificationManager manager = manager(context);
        if (manager.getNotificationChannel(CHANNEL) != null) return;
        NotificationChannel channel =
                new NotificationChannel(CHANNEL, "Notifications", NotificationManager.IMPORTANCE_HIGH);
        channel.setShowBadge(true);
        manager.createNotificationChannel(channel);
    }

    static void setForegroundPresentation(Context context, boolean alert, boolean sound) {
        preferences(context).edit().putBoolean(FOREGROUND_ALERT, alert).putBoolean(FOREGROUND_SOUND, sound).apply();
    }

    public static boolean showsInForeground(Context context, boolean unlessSet) {
        return preferences(context).getBoolean(FOREGROUND_ALERT, unlessSet);
    }

    public static boolean isSilentInForeground(Context context) {
        return !preferences(context).getBoolean(FOREGROUND_SOUND, true);
    }

    static void setBadge(Context context, int count) {
        preferences(context).edit().putInt(BADGE, count).apply();
    }

    static void close(Context context, String id) {
        manager(context).cancel(id, NOTIFICATION_ID);
    }

    public static boolean show(Context context, String id, String title, String body, boolean silent) {
        if (!NotificationPermission.state(context).equals("granted")) return false;
        ensureChannel(context);
        Notification.Builder builder = new Notification.Builder(context, CHANNEL);
        if (silent) builder.setGroup(SILENT_GROUP).setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY);
        int icon = context.getApplicationInfo().icon;
        builder.setSmallIcon(icon != 0 ? icon : android.R.drawable.ic_dialog_info)
                .setContentTitle(title)
                .setAutoCancel(true)
                .setShowWhen(true);
        if (!body.isEmpty()) builder.setContentText(body);
        int badge = preferences(context).getInt(BADGE, 0);
        if (badge > 0) builder.setNumber(badge);
        Intent launch = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        if (launch != null) {
            launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
            launch.putExtra(PRESS_EXTRA, id);
            builder.setContentIntent(PendingIntent.getActivity(context, id.hashCode(), launch,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        }
        manager(context).notify(id, NOTIFICATION_ID, builder.build());
        return true;
    }
}
