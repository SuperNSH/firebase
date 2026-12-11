package dev.nsh.firebase.messaging;

import android.Manifest;
import android.app.Activity;
import android.app.Fragment;
import android.app.FragmentManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

@SuppressWarnings("deprecation")
public final class NotificationPermission extends Fragment {
    private static final String TAG = "dev.nsh.firebase.NotificationPermission";
    private static final String ASKED = "asked";
    private static final int REQUEST = 0x4f10;

    private final List<Runnable> waiting = new ArrayList<>();

    public static String state(Context context) {
        if (granted(context)) return LocalNotifications.manager(context).areNotificationsEnabled() ? "granted" : "denied";
        boolean asked = LocalNotifications.preferences(context).getBoolean(ASKED, false);
        return asked || !declared(context) ? "denied" : "default";
    }

    static boolean canAsk(Context context) {
        return !granted(context) && declared(context);
    }

    private static boolean granted(Context context) {
        return Build.VERSION.SDK_INT < 33
                || context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                        == PackageManager.PERMISSION_GRANTED;
    }

    private static boolean declared(Context context) {
        try {
            String[] permissions = context.getPackageManager()
                    .getPackageInfo(context.getPackageName(), PackageManager.GET_PERMISSIONS).requestedPermissions;
            return permissions != null
                    && Arrays.asList(permissions).contains(Manifest.permission.POST_NOTIFICATIONS);
        } catch (PackageManager.NameNotFoundException unknown) {
            return false;
        }
    }

    static void ask(Activity activity, Runnable answered) {
        FragmentManager fragments = activity.getFragmentManager();
        NotificationPermission asking = (NotificationPermission) fragments.findFragmentByTag(TAG);
        if (asking == null) {
            asking = new NotificationPermission();
            fragments.beginTransaction().add(asking, TAG).commitNowAllowingStateLoss();
        }
        asking.waiting.add(answered);
        if (asking.waiting.size() == 1) {
            asking.requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, REQUEST);
        }
    }

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        setRetainInstance(true);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] answers) {
        if (code != REQUEST) return;
        if (answers.length > 0 && getActivity() != null) {
            LocalNotifications.preferences(getActivity()).edit().putBoolean(ASKED, true).apply();
        }
        answer();
    }

    @Override
    public void onDestroy() {
        super.onDestroy();
        answer();
    }

    private void answer() {
        List<Runnable> answered = new ArrayList<>(waiting);
        waiting.clear();
        for (Runnable one : answered) one.run();
    }
}
