package dev.nsh.firebase.messaging;

import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;

public final class NshFirebaseMessagingService extends FirebaseMessagingService {
    @Override
    public void onNewToken(String token) {
        MessagingEvents.tokenRefreshed(token);
        PushBridge.tokenRefreshed(token);
    }

    @Override
    public void onMessageReceived(RemoteMessage message) {
        RemoteMessages.received(getApplicationContext(), message);
    }

    @Override
    public void onDeletedMessages() {
        MessagingEvents.deletedMessages();
    }

    @Override
    public void onMessageSent(String messageId) {
        MessagingEvents.messageSent(messageId);
    }

    @Override
    public void onSendError(String messageId, Exception error) {
        MessagingEvents.sendError(messageId, error);
    }

    @Override
    public void onRegistered(String installationId) {
        MessagingEvents.registered(installationId);
    }

    @Override
    public void onUnregistered(String installationId) {
        MessagingEvents.unregistered();
    }
}
