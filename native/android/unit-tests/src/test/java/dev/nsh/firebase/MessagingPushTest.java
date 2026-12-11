package dev.nsh.firebase;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.messaging.RemoteMessage;

import dev.nsh.firebase.messaging.MessagingHandlers;
import dev.nsh.firebase.messaging.NotificationPresses;
import dev.nsh.firebase.messaging.NshFirebaseMessagingService;
import dev.nsh.firebase.messaging.PushBridge;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
public class MessagingPushTest {
    private static final String PRESS_EXTRA = "dev.nsh.firebase.NOTIFICATION";

    private Context context;
    private final List<String> events = Collections.synchronizedList(new ArrayList<>());

    @Before
    public void listen() {
        context = RuntimeEnvironment.getApplication();
        NshFirebaseActivities.setCurrent(null);
        NshFirebaseEvents.setSink((name, payload) -> events.add(name + " " + payload));
        FirebaseApp.initializeApp(context, new FirebaseOptions.Builder()
                .setApplicationId("1:123456789012:android:abc123def456")
                .setApiKey("AIzaSyFAKE-nsh-firebase-demo-0000000000")
                .setProjectId("demo-nsh")
                .setGcmSenderId("123456789012")
                .build());
    }

    @After
    public void forget() {
        NshFirebaseActivities.setCurrent(null);
        FirebaseApp.clearInstancesForTest();
    }

    private static RemoteMessage data(String id) {
        Bundle extras = new Bundle();
        extras.putString("google.message_id", id);
        extras.putString("from", "123456789012");
        extras.putString("order", "7");
        return new RemoteMessage(extras);
    }

    private JSONObject payload(int index, String name) throws JSONException {
        String event = events.get(index);
        assertTrue(event, event.startsWith(name + " "));
        return new JSONObject(event.substring(name.length() + 1));
    }

    private String backgroundId() throws InterruptedException, JSONException {
        for (int i = 0; i < 250; i++) {
            if (!events.isEmpty()) return payload(0, Wire.EVENT_MESSAGING_BACKGROUND_MESSAGE).getString("id");
            Thread.sleep(20);
        }
        return null;
    }

    private boolean backgroundDone(String id, String result) throws JSONException {
        AtomicReference<Boolean> answer = new AtomicReference<>();
        MessagingHandlers.backgroundDone(context, new JSONObject().put("id", id).put("result", result),
                new NshFirebaseReply((ok, value) -> answer.set(ok)));
        assertNotNull("backgroundDone answered", answer.get());
        return answer.get();
    }

    @Test
    public void aMessageWhileTheAppIsGoneIsDeliveredAtTheNextStart() throws JSONException {
        Robolectric.setupService(NshFirebaseMessagingService.class).onMessageReceived(data("kept-1"));
        assertTrue(events.toString(), events.isEmpty());
        PushBridge.attach(context);
        assertEquals(1, events.size());
        JSONObject event = payload(0, Wire.EVENT_MESSAGING_BACKGROUND_MESSAGE);
        assertEquals("kept-1", event.getJSONObject("message").getString("messageId"));
        assertFalse(event.getString("id").isEmpty());
        PushBridge.attach(context);
        assertEquals("a kept message is delivered once", 1, events.size());
    }

    @Test
    public void aBackgroundMessageHoldsTheServiceUntilItIsAnswered() throws Exception {
        PushBridge.attach(context);
        Activity activity = Robolectric.buildActivity(Activity.class).create().get();
        NshFirebaseActivities.setCurrent(activity);
        assertFalse(NshFirebaseActivities.inForeground());
        NshFirebaseMessagingService service = Robolectric.setupService(NshFirebaseMessagingService.class);
        Thread delivery = new Thread(() -> service.onMessageReceived(data("bg-1")));
        delivery.start();
        String id = backgroundId();
        assertNotNull("a background message was emitted", id);
        assertEquals("bg-1", payload(0, Wire.EVENT_MESSAGING_BACKGROUND_MESSAGE)
                .getJSONObject("message").getString("messageId"));
        Thread.sleep(200);
        assertTrue("the service waits for the app", delivery.isAlive());
        assertTrue(backgroundDone(id, "newData"));
        delivery.join(2000);
        assertFalse("the service returns once the app answers", delivery.isAlive());
    }

    @Test
    public void backgroundDoneChecksItsResultAndToleratesAnUnknownId() throws JSONException {
        assertFalse(backgroundDone("nobody", "later"));
        assertTrue(backgroundDone("nobody", "noData"));
    }

    @Test
    public void aPressFromNshCarriesItsMessage() throws JSONException {
        PushBridge.attach(context);
        PushBridge.pressed(new JSONObject().put("google.message_id", "p-1").put("order", "7").toString());
        assertEquals(1, events.size());
        JSONObject event = payload(0, Wire.EVENT_MESSAGING_PRESS);
        assertEquals("p-1", event.getString("id"));
        assertEquals("7", event.getJSONObject("message").getJSONObject("data").getString("order"));
        PushBridge.pressed("not json");
        assertEquals(1, events.size());
    }

    @Test
    public void aLocalPressThatLaunchedTheAppIsReportedOnce() throws JSONException {
        PushBridge.attach(context);
        NotificationPresses.launchedBy(context, new Intent().putExtra(PRESS_EXTRA, "local-1"));
        String press = new JSONObject().put(PRESS_EXTRA, "local-1").toString();
        PushBridge.pressed(press);
        assertEquals(1, events.size());
        assertEquals("local-1", payload(0, Wire.EVENT_MESSAGING_PRESS).getString("id"));
        PushBridge.pressed(press);
        assertEquals("a later press of it counts", 2, events.size());
    }
}
