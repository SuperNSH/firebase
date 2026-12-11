package dev.nsh.firebase.messaging;

import android.content.Context;
import android.net.Uri;

import com.google.firebase.messaging.RemoteMessage;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseJson;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.UUID;

public final class RemoteMessages {
    private RemoteMessages() {}

    public static JSONObject json(RemoteMessage message) throws JSONException {
        JSONObject json = new JSONObject();
        json.putOpt("messageId", message.getMessageId());
        json.put("data", new JSONObject(message.getData()));
        RemoteMessage.Notification notification = message.getNotification();
        json.put("notification", notification == null ? JSONObject.NULL : json(notification));
        if (message.getSentTime() > 0) json.put("sentTime", message.getSentTime());
        json.putOpt("from", message.getFrom());
        json.putOpt("to", message.getTo());
        json.putOpt("collapseKey", message.getCollapseKey());
        json.putOpt("messageType", message.getMessageType());
        json.put("ttl", message.getTtl());
        json.put("priority", message.getPriority());
        json.put("originalPriority", message.getOriginalPriority());
        return json;
    }

    private static JSONObject json(RemoteMessage.Notification notification) throws JSONException {
        JSONObject android = new JSONObject();
        android.putOpt("channelId", notification.getChannelId());
        android.putOpt("clickAction", notification.getClickAction());
        android.putOpt("color", notification.getColor());
        android.putOpt("count", notification.getNotificationCount());
        android.putOpt("imageUrl", text(notification.getImageUrl()));
        android.putOpt("link", text(notification.getLink()));
        android.put("localOnly", notification.getLocalOnly());
        android.putOpt("priority", notification.getNotificationPriority());
        android.putOpt("smallIcon", notification.getIcon());
        android.putOpt("sound", notification.getSound());
        android.putOpt("tag", notification.getTag());
        android.putOpt("ticker", notification.getTicker());
        android.putOpt("visibility", notification.getVisibility());
        JSONObject json = new JSONObject();
        json.putOpt("title", notification.getTitle());
        json.putOpt("titleLocKey", notification.getTitleLocalizationKey());
        json.putOpt("titleLocArgs", NshFirebaseJson.array(notification.getTitleLocalizationArgs()));
        json.putOpt("body", notification.getBody());
        json.putOpt("bodyLocKey", notification.getBodyLocalizationKey());
        json.putOpt("bodyLocArgs", NshFirebaseJson.array(notification.getBodyLocalizationArgs()));
        json.put("android", android);
        return json;
    }

    private static String text(Uri uri) {
        return uri == null ? null : uri.toString();
    }

    static String id(RemoteMessage message) {
        return message.getMessageId() != null ? message.getMessageId() : String.valueOf(message.getSentTime());
    }

    public static void showNotification(Context context, RemoteMessage message, boolean silent) {
        RemoteMessage.Notification notification = message.getNotification();
        if (notification == null) return;
        String id = message.getData().get("id");
        LocalNotifications.show(context, id == null ? id(message) : id,
                notification.getTitle() == null ? "" : notification.getTitle(),
                notification.getBody() == null ? "" : notification.getBody(), silent);
    }

    static void received(Context context, RemoteMessage message) {
        try {
            JSONObject json = json(message);
            if (!PushBridge.isLive()) {
                StoredMessages.keep(context, json);
                return;
            }
            if (!NshFirebaseActivities.inForeground()) {
                inBackground(json, message);
                return;
            }
            if (LocalNotifications.showsInForeground(context, false)) {
                showNotification(context, message, LocalNotifications.isSilentInForeground(context));
            }
            NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_MESSAGE, json);
            PushBridge.notification(id(message), message.getData());
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }

    private static void inBackground(JSONObject json, RemoteMessage message) throws JSONException {
        String id = UUID.randomUUID().toString();
        BackgroundWork work = BackgroundWork.begin(id);
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_BACKGROUND_MESSAGE,
                new JSONObject().put("id", id).put("message", json));
        if (!PushBridge.background(id, message.getData())) BackgroundWork.finished(id);
        work.await(BackgroundWork.LIMIT_MS);
    }
}
