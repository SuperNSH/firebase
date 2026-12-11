package dev.nsh.firebase.messaging;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

import com.google.firebase.messaging.RemoteMessage;

import org.json.JSONException;

public final class NshFirebaseMessagingReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (intent.getStringExtra("google.message_id") == null) return;
        String type = intent.getStringExtra("message_type");
        if (type != null && !type.equals("gcm")) return;
        RemoteMessage message = new RemoteMessage(intent.getExtras());
        if (message.getNotification() == null) return;
        try {
            StoredMessages.add(context, RemoteMessages.json(message));
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }
}
