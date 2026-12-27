package dev.nsh.firebase.inappmessaging;

import com.google.firebase.inappmessaging.model.Action;
import com.google.firebase.inappmessaging.model.BannerMessage;
import com.google.firebase.inappmessaging.model.CampaignMetadata;
import com.google.firebase.inappmessaging.model.CardMessage;
import com.google.firebase.inappmessaging.model.ImageData;
import com.google.firebase.inappmessaging.model.ImageOnlyMessage;
import com.google.firebase.inappmessaging.model.InAppMessage;
import com.google.firebase.inappmessaging.model.MessageType;
import com.google.firebase.inappmessaging.model.ModalMessage;
import com.google.firebase.inappmessaging.model.Text;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

final class MessageContent {
    static final class Button {
        final String id;
        final String title;

        Button(String id, String title) {
            this.id = id;
            this.title = title;
        }
    }

    final JSONObject json = new JSONObject();
    final Map<String, Action> actions = new HashMap<>();
    final List<Button> buttons = new ArrayList<>();
    final String id;
    String title;
    String body;
    String imageUrl;
    boolean imageOnly;

    MessageContent(InAppMessage message) throws JSONException {
        JSONObject campaign = campaign(message);
        id = campaign.getString("campaignId");
        json.put("campaign", campaign);
        json.put("messageType", type(message.getMessageType()));
        if (message.getData() != null) json.put("data", new JSONObject(message.getData()));
        if (message instanceof CardMessage) {
            CardMessage card = (CardMessage) message;
            describe(card.getTitle(), card.getBody(), card.getBackgroundHexColor());
            imageUrl = url(card.getPortraitImageData());
            json.putOpt("imageUrl", imageUrl);
            json.putOpt("landscapeImageUrl", url(card.getLandscapeImageData()));
            add("primary", "primaryAction", card.getPrimaryAction());
            add("secondary", "secondaryAction", card.getSecondaryAction());
        } else if (message instanceof ModalMessage) {
            ModalMessage modal = (ModalMessage) message;
            describe(modal.getTitle(), modal.getBody(), modal.getBackgroundHexColor());
            imageUrl = url(modal.getImageData());
            json.putOpt("imageUrl", imageUrl);
            add("action", "action", modal.getAction());
        } else if (message instanceof BannerMessage) {
            BannerMessage banner = (BannerMessage) message;
            describe(banner.getTitle(), banner.getBody(), banner.getBackgroundHexColor());
            imageUrl = url(banner.getImageData());
            json.putOpt("imageUrl", imageUrl);
            add("action", "action", banner.getAction());
        } else if (message instanceof ImageOnlyMessage) {
            ImageOnlyMessage image = (ImageOnlyMessage) message;
            title = campaign.optString("campaignName", null);
            imageUrl = url(image.getImageData());
            imageOnly = true;
            json.putOpt("imageUrl", imageUrl);
            add("action", "action", image.getAction());
        } else {
            title = campaign.optString("campaignName", null);
        }
    }

    static JSONObject campaign(InAppMessage message) throws JSONException {
        CampaignMetadata metadata = message.getCampaignMetadata();
        JSONObject campaign = new JSONObject();
        if (metadata == null) return campaign.put("campaignId", "");
        campaign.put("campaignId", metadata.getCampaignId() == null ? "" : metadata.getCampaignId());
        campaign.putOpt("campaignName", metadata.getCampaignName());
        campaign.put("isTestMessage", metadata.getIsTestMessage());
        return campaign;
    }

    private static String type(MessageType type) {
        if (type == null) return "unknown";
        switch (type) {
            case BANNER: return "banner";
            case MODAL: return "modal";
            case CARD: return "card";
            case IMAGE_ONLY: return "imageOnly";
            default: return "unknown";
        }
    }

    private void describe(Text title, Text body, String background) throws JSONException {
        this.title = title == null ? null : title.getText();
        this.body = body == null ? null : body.getText();
        json.putOpt("title", text(title));
        json.putOpt("body", text(body));
        json.putOpt("backgroundHexColor", background);
    }

    private void add(String id, String key, Action action) throws JSONException {
        if (action == null) return;
        com.google.firebase.inappmessaging.model.Button button = action.getButton();
        String buttonText = button == null || button.getText() == null ? null : button.getText().getText();
        if (action.getActionUrl() == null && buttonText == null) return;
        JSONObject wire = new JSONObject().put("id", id);
        wire.putOpt("actionUrl", action.getActionUrl());
        wire.putOpt("buttonText", buttonText);
        if (button != null) {
            wire.putOpt("buttonTextHexColor", button.getText() == null ? null : button.getText().getHexColor());
            wire.putOpt("buttonBackgroundHexColor", button.getButtonHexColor());
        }
        json.put(key, wire);
        actions.put(id, action);
        buttons.add(new Button(id, buttonText == null ? "Open" : buttonText));
    }

    private static JSONObject text(Text text) throws JSONException {
        if (text == null || text.getText() == null) return null;
        return new JSONObject().put("text", text.getText()).putOpt("hexColor", text.getHexColor());
    }

    private static String url(ImageData image) {
        return image == null ? null : image.getImageUrl();
    }
}
