package dev.nsh.firebase.inappmessaging;

import com.google.firebase.inappmessaging.FirebaseInAppMessaging;

import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

final class InAppMessagingCalls {
    private InAppMessagingCalls() {}

    static void install() {
        MessageDisplay.get().install(FirebaseInAppMessaging.getInstance());
    }

    static void handle(String name, JSONObject json, NshFirebaseReply reply) throws JSONException {
        FirebaseInAppMessaging messaging = FirebaseInAppMessaging.getInstance();
        MessageDisplay display = MessageDisplay.get();
        display.install(messaging);
        switch (name) {
            case Wire.IN_APP_MESSAGING_TRIGGER_EVENT: {
                String event = new Wire.InAppMessagingTriggerEventArgs(json).name;
                if (event.isEmpty()) throw new IllegalArgumentException("triggerEvent needs an event name");
                messaging.triggerEvent(event);
                reply.resolve();
                return;
            }
            case Wire.IN_APP_MESSAGING_SET_SUPPRESSED:
                messaging.setMessagesSuppressed(new Wire.InAppMessagingSetSuppressedArgs(json).suppressed);
                reply.resolve();
                return;
            case Wire.IN_APP_MESSAGING_SET_DATA_COLLECTION_ENABLED:
                messaging.setAutomaticDataCollectionEnabled(
                        new Wire.InAppMessagingSetDataCollectionEnabledArgs(json).enabled);
                reply.resolve();
                return;
            case Wire.IN_APP_MESSAGING_STATUS:
                reply.resolve(Wire.inAppMessagingStatusReply(
                        messaging.areMessagesSuppressed(), messaging.isAutomaticDataCollectionEnabled()));
                return;
            case Wire.IN_APP_MESSAGING_SET_CUSTOM_DISPLAY:
                display.setCustom(new Wire.InAppMessagingSetCustomDisplayArgs(json).enabled);
                reply.resolve();
                return;
            case Wire.IN_APP_MESSAGING_REPORT: {
                Wire.InAppMessagingReportArgs args = new Wire.InAppMessagingReportArgs(json);
                display.report(args.messageId, args.action, args.detail);
                reply.resolve();
                return;
            }
            default:
                reply.fail("core/unavailable", "no native handler for " + name);
        }
    }
}
