package dev.nsh.firebase.host;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.util.Log;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import com.longbridge.nsh.NshView;

import dev.nsh.firebase.NshFirebase;

public final class MainActivity extends Activity {
    private static final String TAG = "nsh-firebase-host";

    private NshView nsh;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        float d = getResources().getDisplayMetrics().density;

        NshFirebase.init(this);

        LinearLayout column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setPadding(Math.round(20 * d), Math.round(48 * d), Math.round(20 * d), Math.round(20 * d));
        column.setBackgroundColor(Color.WHITE);

        TextView title = new TextView(this);
        title.setText("nsh-firebase host");
        title.setTextSize(24);
        title.setTextColor(Color.BLACK);
        column.addView(title);

        TextView status = new TextView(this);
        status.setTextSize(12);
        status.setTextColor(0xff57606a);
        status.setText("waiting for the app…");
        ScrollView statusScroll = new ScrollView(this);
        statusScroll.addView(status);
        column.addView(statusScroll, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Math.round(110 * d)));

        nsh = new NshView(this);
        nsh.setGrantedCapabilities("{ \"host\": [\"firebase.*\"],"
                + "\"network\": { \"hosts\": [\"127.0.0.1\"] } }");
        nsh.setErrorListener(message -> Log.e(TAG, message));
        NshFirebase.setListener(line -> runOnUiThread(() -> status.append("\n" + line)));
        NshFirebase.register(nsh);
        NshFirebase.handleNotificationIntent(getIntent());

        FrameLayout frame = new FrameLayout(this);
        GradientDrawable border = new GradientDrawable();
        border.setStroke(Math.round(2 * d), 0xff1a7f37);
        frame.setBackground(border);
        frame.addView(nsh, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        column.addView(frame, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));

        setContentView(column);
        if (nsh.loadAssetBundle("nsh")) NshFirebase.appLoaded();
        else Log.e(TAG, "the nsh bundle failed to load; queued firebase.messaging events stay pending");
    }

    @Override
    protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent);
        NshFirebase.handleNotificationIntent(intent);
    }

    @Override
    protected void onDestroy() {
        NshFirebase.setListener(null);
        nsh.destroy();
        super.onDestroy();
    }
}
