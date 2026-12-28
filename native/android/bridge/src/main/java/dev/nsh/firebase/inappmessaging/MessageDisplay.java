package dev.nsh.firebase.inappmessaging;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Bitmap;
import android.os.Handler;
import android.os.Looper;
import android.widget.ImageView;

import com.google.firebase.inappmessaging.FirebaseInAppMessaging;
import com.google.firebase.inappmessaging.FirebaseInAppMessagingDisplay;
import com.google.firebase.inappmessaging.FirebaseInAppMessagingDisplayCallbacks;
import com.google.firebase.inappmessaging.FirebaseInAppMessagingDisplayCallbacks.InAppMessagingDismissType;
import com.google.firebase.inappmessaging.FirebaseInAppMessagingDisplayCallbacks.InAppMessagingErrorReason;
import com.google.firebase.inappmessaging.model.Action;
import com.google.firebase.inappmessaging.model.InAppMessage;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseException;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.HashMap;
import java.util.Map;

final class MessageDisplay implements FirebaseInAppMessagingDisplay {
    private static final MessageDisplay INSTANCE = new MessageDisplay();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static final class Shown {
        final InAppMessage message;
        final FirebaseInAppMessagingDisplayCallbacks callbacks;
        final Map<String, Action> actions;

        Shown(InAppMessage message, FirebaseInAppMessagingDisplayCallbacks callbacks, Map<String, Action> actions) {
            this.message = message;
            this.callbacks = callbacks;
            this.actions = actions;
        }
    }

    private final Map<String, Shown> shown = new HashMap<>();
    private FirebaseInAppMessaging installedOn;
    private volatile boolean custom;

    private MessageDisplay() {}

    static MessageDisplay get() {
        return INSTANCE;
    }

    synchronized void install(FirebaseInAppMessaging messaging) {
        if (installedOn == messaging) return;
        messaging.setMessageDisplayComponent(this);
        installedOn = messaging;
    }

    void setCustom(boolean enabled) {
        custom = enabled;
    }

    @Override
    public void displayMessage(InAppMessage message, FirebaseInAppMessagingDisplayCallbacks callbacks) {
        MAIN.post(() -> show(message, callbacks));
    }

    private void show(InAppMessage message, FirebaseInAppMessagingDisplayCallbacks callbacks) {
        MessageContent content;
        try {
            content = new MessageContent(message);
        } catch (JSONException unreadable) {
            callbacks.displayErrorEncountered(InAppMessagingErrorReason.UNSPECIFIED_RENDER_ERROR);
            return;
        }
        String id = content.id;
        shown.put(id, new Shown(message, callbacks, content.actions));
        if (custom) {
            try {
                NshFirebaseEvents.emit(Wire.EVENT_IN_APP_MESSAGING_DISPLAY,
                        new JSONObject().put("message", content.json));
            } catch (JSONException impossible) {
                throw new AssertionError(impossible);
            }
        } else {
            present(id, content);
        }
    }

    private void present(String id, MessageContent content) {
        if (content.imageUrl == null) {
            open(id, content, null);
            return;
        }
        new Thread(() -> {
            Bitmap image = MessageImage.fetch(content.imageUrl);
            MAIN.post(() -> {
                if (!shown.containsKey(id)) return;
                if (image == null
                        && !MessageImage.worthShowingWithoutImage(content.imageOnly, content.title, content.body)) {
                    reportQuietly(id, "error", "imageFetch");
                } else {
                    open(id, content, image);
                }
            });
        }, "nsh-firebase-message-image").start();
    }

    private void open(String id, MessageContent content, Bitmap image) {
        Activity activity = NshFirebaseActivities.current();
        if (activity == null) {
            reportQuietly(id, "error", null);
            return;
        }
        AlertDialog.Builder builder = new AlertDialog.Builder(activity)
                .setTitle(image != null && content.imageOnly ? null : content.title)
                .setMessage(content.body)
                .setNegativeButton("Close", (dialog, which) -> reportQuietly(id, "dismiss", "clickedCancel"))
                .setOnCancelListener(dialog -> reportQuietly(id, "dismiss", "unknown"));
        MessageContent.Button primary = content.buttons.size() > 0 ? content.buttons.get(0) : null;
        MessageContent.Button secondary = content.buttons.size() > 1 ? content.buttons.get(1) : null;
        if (primary != null) {
            builder.setPositiveButton(primary.title, (dialog, which) -> reportQuietly(id, "click", primary.id));
        }
        if (secondary != null) {
            builder.setNeutralButton(secondary.title, (dialog, which) -> reportQuietly(id, "click", secondary.id));
        }
        if (image != null) {
            ImageView picture = new ImageView(activity);
            picture.setImageBitmap(image);
            picture.setAdjustViewBounds(true);
            builder.setView(picture);
        }
        AlertDialog dialog = builder.create();
        dialog.setOnShowListener(shownDialog -> reportQuietly(id, "impression", null));
        dialog.show();
    }

    private void reportQuietly(String id, String action, String detail) {
        try {
            report(id, action, detail);
        } catch (NshFirebaseException | JSONException ignored) {
        }
    }

    void report(String id, String action, String detail) throws JSONException {
        Shown current = shown.get(id);
        if (current == null) {
            throw new NshFirebaseException("in-app-messaging/sdk-error", "no in-app message with that id is on screen");
        }
        JSONObject campaign = MessageContent.campaign(current.message);
        switch (action) {
            case "impression":
                current.callbacks.impressionDetected();
                NshFirebaseEvents.emit(Wire.EVENT_IN_APP_MESSAGING_IMPRESSION, new JSONObject().put("campaign", campaign));
                return;
            case "click": {
                shown.remove(id);
                Action chosen = current.actions.get(detail == null ? "action" : detail);
                if (chosen == null) chosen = current.message.getAction();
                JSONObject clicked = new JSONObject();
                if (chosen != null) {
                    current.callbacks.messageClicked(chosen);
                    clicked.putOpt("actionUrl", chosen.getActionUrl());
                    if (chosen.getButton() != null && chosen.getButton().getText() != null) {
                        clicked.putOpt("buttonText", chosen.getButton().getText().getText());
                    }
                } else {
                    current.callbacks.messageDismissed(InAppMessagingDismissType.CLICK);
                }
                NshFirebaseEvents.emit(Wire.EVENT_IN_APP_MESSAGING_CLICKED,
                        new JSONObject().put("campaign", campaign).put("action", clicked));
                return;
            }
            case "dismiss":
                shown.remove(id);
                current.callbacks.messageDismissed(dismissType(detail));
                NshFirebaseEvents.emit(Wire.EVENT_IN_APP_MESSAGING_DISMISSED, new JSONObject()
                        .put("campaign", campaign).put("reason", detail == null ? "unknown" : detail));
                return;
            case "error":
                shown.remove(id);
                current.callbacks.displayErrorEncountered(errorReason(detail));
                NshFirebaseEvents.emit(Wire.EVENT_IN_APP_MESSAGING_DISPLAY_ERROR, new JSONObject()
                        .put("campaign", campaign).put("code", "in-app-messaging/sdk-error"));
                return;
            default:
                throw new IllegalArgumentException("report takes impression, click, dismiss or error");
        }
    }

    private static InAppMessagingDismissType dismissType(String detail) {
        if ("swipe".equals(detail)) return InAppMessagingDismissType.SWIPE;
        if ("clickedCancel".equals(detail)) return InAppMessagingDismissType.CLICK;
        if ("auto".equals(detail)) return InAppMessagingDismissType.AUTO;
        return InAppMessagingDismissType.UNKNOWN_DISMISS_TYPE;
    }

    private static InAppMessagingErrorReason errorReason(String detail) {
        if ("imageFetch".equals(detail)) return InAppMessagingErrorReason.IMAGE_FETCH_ERROR;
        if ("imageDisplay".equals(detail)) return InAppMessagingErrorReason.IMAGE_DISPLAY_ERROR;
        if ("imageUnsupportedFormat".equals(detail)) return InAppMessagingErrorReason.IMAGE_UNSUPPORTED_FORMAT;
        return InAppMessagingErrorReason.UNSPECIFIED_RENDER_ERROR;
    }
}
