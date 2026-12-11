package dev.nsh.firebase.messaging;

import android.app.Activity;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.messaging.FirebaseMessaging;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseException;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Arrays;
import java.util.List;

public final class MessagingHandlers {
    private static final List<String> BACKGROUND_RESULTS = Arrays.asList("newData", "noData", "failed");

    private MessagingHandlers() {}

    private static FirebaseMessaging messaging() {
        return FirebaseMessaging.getInstance();
    }

    private static String tokenFailed(Throwable error) {
        return "messaging/token-failed";
    }

    private static String topicFailed(Throwable error) {
        return error instanceof IllegalArgumentException ? "messaging/invalid-topic" : "messaging/unknown";
    }

    private static void requireOwnSender(String senderId) {
        if (senderId != null && !senderId.equals(FirebaseApp.getInstance().getOptions().getGcmSenderId())) {
            throw new NshFirebaseException("core/unavailable", "Android has tokens only for the app's own sender id");
        }
    }

    public static void token(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        requireOwnSender(new Wire.MessagingTokenArgs(json).senderId);
        NshFirebaseTasks.answer(messaging().getToken(), reply, MessagingHandlers::tokenFailed, token -> {
            if (token == null || token.isEmpty()) {
                throw new NshFirebaseException("messaging/token-failed", "Firebase gave no token");
            }
            return Wire.messagingTokenReply(token);
        });
    }

    public static void deleteToken(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        requireOwnSender(new Wire.MessagingDeleteTokenArgs(json).senderId);
        NshFirebaseTasks.finish(messaging().deleteToken(), reply, MessagingHandlers::tokenFailed);
    }

    public static void register(Context context, JSONObject json, NshFirebaseReply reply) {
        NshFirebaseTasks.finish(messaging().register(), reply, MessagingHandlers::tokenFailed);
    }

    public static void unregister(Context context, JSONObject json, NshFirebaseReply reply) {
        NshFirebaseTasks.finish(messaging().unregister(), reply, MessagingHandlers::tokenFailed);
    }

    public static void subscribe(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String topic = new Wire.MessagingSubscribeArgs(json).topic;
        NshFirebaseTasks.answer(messaging().subscribeToTopic(topic), reply, MessagingHandlers::topicFailed,
                done -> Wire.messagingSubscribeReply(topic));
    }

    public static void unsubscribe(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String topic = new Wire.MessagingUnsubscribeArgs(json).topic;
        NshFirebaseTasks.answer(messaging().unsubscribeFromTopic(topic), reply, MessagingHandlers::topicFailed,
                done -> Wire.messagingUnsubscribeReply(topic));
    }

    public static void isAutoInitEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.messagingIsAutoInitEnabledReply(messaging().isAutoInitEnabled()));
    }

    public static void setAutoInitEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        messaging().setAutoInitEnabled(new Wire.MessagingSetAutoInitEnabledArgs(json).enabled);
        reply.resolve();
    }

    public static void isDeliveryMetricsExport(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.messagingIsDeliveryMetricsExportReply(
                messaging().deliveryMetricsExportToBigQueryEnabled()));
    }

    public static void setDeliveryMetricsExport(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        messaging().setDeliveryMetricsExportToBigQuery(new Wire.MessagingSetDeliveryMetricsExportArgs(json).enabled);
        reply.resolve();
    }

    public static void isNotificationDelegation(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.messagingIsNotificationDelegationReply(messaging().isNotificationDelegationEnabled()));
    }

    public static void setNotificationDelegation(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        NshFirebaseTasks.finish(messaging().setNotificationDelegationEnabled(
                new Wire.MessagingSetNotificationDelegationArgs(json).enabled), reply, error -> "messaging/unknown");
    }

    public static void nothingToDo(Context context, JSONObject json, NshFirebaseReply reply) {
        reply.resolve();
    }

    public static void isRegisteredForRemoteMessages(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.messagingIsRegisteredForRemoteMessagesReply(true));
    }

    public static void backgroundDone(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.MessagingBackgroundDoneArgs args = new Wire.MessagingBackgroundDoneArgs(json);
        if (!BACKGROUND_RESULTS.contains(args.result)) {
            reply.fail("core/invalid-argument", "a background result is newData, noData or failed");
            return;
        }
        BackgroundWork.answered(args.id);
        reply.resolve();
    }

    public static void initialMessage(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        reply.resolve(Wire.messagingInitialMessageReply(NotificationPresses.takeInitialMessage()));
    }

    public static void setForegroundPresentation(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.MessagingSetForegroundPresentationArgs args = new Wire.MessagingSetForegroundPresentationArgs(json);
        LocalNotifications.setForegroundPresentation(context, args.alert, args.sound);
        reply.resolve();
    }

    private static JSONObject permissionReply(Context context) throws JSONException {
        String permission = NotificationPermission.state(context);
        String status = permission.equals("granted") ? "authorized"
                : permission.equals("denied") ? "denied" : "notDetermined";
        return Wire.messagingPermissionReply(permission, status, null);
    }

    public static void permission(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        reply.resolve(permissionReply(context));
    }

    public static void requestPermission(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        if (!NotificationPermission.canAsk(context)) {
            reply.resolve(permissionReply(context));
            return;
        }
        Activity activity = NshFirebaseActivities.current();
        if (activity == null) {
            reply.fail("core/unavailable", "asking for notifications needs an Activity in front");
            return;
        }
        NotificationPermission.ask(activity, () -> {
            try {
                reply.resolve(permissionReply(context));
            } catch (JSONException impossible) {
                reply.fail("core/host-error", impossible);
            }
        });
    }

    public static void createChannel(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.MessagingCreateChannelArgs args = new Wire.MessagingCreateChannelArgs(json);
        if (args.id.isEmpty() || args.name.isEmpty()
                || args.importance < NotificationManager.IMPORTANCE_NONE
                || args.importance > NotificationManager.IMPORTANCE_MAX) {
            reply.fail("core/invalid-argument", "a channel needs an id, a name and an importance from 0 to 5");
            return;
        }
        NotificationChannel channel = new NotificationChannel(args.id, args.name, (int) args.importance);
        channel.setDescription(args.description);
        LocalNotifications.manager(context).createNotificationChannel(channel);
        reply.resolve();
    }

    public static void show(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.MessagingShowArgs args = new Wire.MessagingShowArgs(json);
        reply.resolve(Wire.messagingShowReply(LocalNotifications.show(
                context, args.id, args.title, args.body, Boolean.TRUE.equals(args.silent))));
    }

    public static void close(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        LocalNotifications.close(context, new Wire.MessagingCloseArgs(json).id);
        reply.resolve();
    }

    public static void setBadge(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        LocalNotifications.setBadge(context, (int) new Wire.MessagingSetBadgeArgs(json).count);
        reply.resolve(Wire.messagingSetBadgeReply(false));
    }
}
