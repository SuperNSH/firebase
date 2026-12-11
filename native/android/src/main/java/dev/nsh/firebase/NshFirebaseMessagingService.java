package dev.nsh.firebase;

import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;

import dev.nsh.firebase.messaging.MessagingEvents;

public class NshFirebaseMessagingService extends FirebaseMessagingService {
    private void received(Runnable event) {
        NshFirebase.received(getApplicationContext(), event);
    }

    @Override
    public void onNewToken(String token) {
        NshFirebase.report("token refreshed");
        received(() -> MessagingEvents.tokenRefreshed(token));
    }

    @Override
    public void onMessageReceived(RemoteMessage message) {
        NshFirebase.onMessageReceived(getApplicationContext(), message);
    }

    @Override
    public void onMessageSent(String messageId) {
        received(() -> MessagingEvents.messageSent(messageId));
    }

    @Override
    public void onSendError(String messageId, Exception error) {
        NshFirebase.report("sendError");
        received(() -> MessagingEvents.sendError(messageId, error));
    }

    @Override
    public void onDeletedMessages() {
        NshFirebase.report("onDeletedMessages");
        received(MessagingEvents::deletedMessages);
    }

    @Override
    public void onRegistered(String installationId) {
        received(() -> MessagingEvents.registered(installationId));
    }

    @Override
    public void onUnregistered(String installationId) {
        received(MessagingEvents::unregistered);
    }
}
