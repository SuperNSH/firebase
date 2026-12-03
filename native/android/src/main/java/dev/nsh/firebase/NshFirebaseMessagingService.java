package dev.nsh.firebase;

import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;

public class NshFirebaseMessagingService extends FirebaseMessagingService {
    @Override
    public void onNewToken(String token) {
        NshFirebase.onTokenRefreshed(getApplicationContext(), token);
    }

    @Override
    public void onMessageReceived(RemoteMessage message) {
        NshFirebase.onMessageReceived(getApplicationContext(), message);
    }

    @Override
    public void onSendError(String messageId, Exception error) {
        NshFirebase.report("sendError " + messageId + ": " + error.getMessage());
    }

    @Override
    public void onDeletedMessages() {
        NshFirebase.report("onDeletedMessages");
    }
}
