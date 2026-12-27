package dev.nsh.firebase.inappmessaging;

import static org.junit.Assert.assertNotNull;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Dialog;
import android.os.Looper;
import android.util.Base64;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;

import com.google.firebase.inappmessaging.FirebaseInAppMessagingDisplayCallbacks;
import com.google.firebase.inappmessaging.model.CampaignMetadata;
import com.google.firebase.inappmessaging.model.ImageData;
import com.google.firebase.inappmessaging.model.ImageOnlyMessage;
import com.google.firebase.inappmessaging.model.MessageType;

import dev.nsh.firebase.NshFirebaseActivities;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowDialog;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
public class MessageImageTest {
    private static final String PIXEL =
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    private static ServerSocket serve(byte[] body) throws IOException {
        ServerSocket server = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"));
        Thread thread = new Thread(() -> {
            try (Socket socket = server.accept()) {
                BufferedReader request = new BufferedReader(
                        new InputStreamReader(socket.getInputStream(), StandardCharsets.US_ASCII));
                String line;
                while ((line = request.readLine()) != null && !line.isEmpty()) continue;
                OutputStream out = socket.getOutputStream();
                out.write(("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close\r\nContent-Length: "
                        + body.length + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
                out.write(body);
                out.flush();
            } catch (IOException closed) {
                throw new AssertionError(closed);
            }
        });
        thread.setDaemon(true);
        thread.start();
        return server;
    }

    private static ImageView image(View view) {
        if (view instanceof ImageView && ((ImageView) view).getDrawable() != null) return (ImageView) view;
        if (!(view instanceof ViewGroup)) return null;
        ViewGroup group = (ViewGroup) view;
        for (int i = 0; i < group.getChildCount(); i++) {
            ImageView found = image(group.getChildAt(i));
            if (found != null) return found;
        }
        return null;
    }

    @Test
    public void anImageMessageShowsItsImage() throws Exception {
        NshFirebaseActivities.setCurrent(Robolectric.buildActivity(Activity.class).setup().get());
        try (ServerSocket server = serve(Base64.decode(PIXEL, Base64.DEFAULT))) {
            ImageData data = mock(ImageData.class);
            when(data.getImageUrl()).thenReturn("http://127.0.0.1:" + server.getLocalPort() + "/a.png");
            CampaignMetadata campaign = mock(CampaignMetadata.class);
            when(campaign.getCampaignId()).thenReturn("image-campaign");
            ImageOnlyMessage message = mock(ImageOnlyMessage.class);
            when(message.getCampaignMetadata()).thenReturn(campaign);
            when(message.getMessageType()).thenReturn(MessageType.IMAGE_ONLY);
            when(message.getImageData()).thenReturn(data);
            FirebaseInAppMessagingDisplayCallbacks callbacks = mock(FirebaseInAppMessagingDisplayCallbacks.class);

            MessageDisplay.get().displayMessage(message, callbacks);

            ImageView shown = null;
            for (int attempt = 0; attempt < 250 && shown == null; attempt++) {
                shadowOf(Looper.getMainLooper()).idle();
                Dialog dialog = ShadowDialog.getLatestDialog();
                if (dialog != null) shown = image(dialog.getWindow().getDecorView());
                if (shown == null) Thread.sleep(20);
            }
            assertNotNull("the message has no image on screen", shown);
            shadowOf(Looper.getMainLooper()).idle();
            verify(callbacks).impressionDetected();
        }
    }
}
