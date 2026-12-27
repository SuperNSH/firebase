package dev.nsh.firebase.inappmessaging;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.SystemClock;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

final class MessageImage {
    private static final int STEP_TIMEOUT_MS = 10_000;
    private static final long TOTAL_TIMEOUT_MS = 30_000;
    private static final int LARGEST_BYTES = 8 * 1024 * 1024;

    private MessageImage() {}

    static Bitmap fetch(String url) {
        HttpURLConnection connection = null;
        try {
            connection = (HttpURLConnection) new URL(url).openConnection();
            connection.setConnectTimeout(STEP_TIMEOUT_MS);
            connection.setReadTimeout(STEP_TIMEOUT_MS);
            byte[] bytes = read(connection);
            return bytes == null ? null : BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
        } catch (IOException | RuntimeException unreadable) {
            return null;
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    private static byte[] read(HttpURLConnection connection) throws IOException {
        long deadline = SystemClock.elapsedRealtime() + TOTAL_TIMEOUT_MS;
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buffer = new byte[16 * 1024];
        try (InputStream stream = connection.getInputStream()) {
            for (int count = stream.read(buffer); count >= 0; count = stream.read(buffer)) {
                bytes.write(buffer, 0, count);
                if (bytes.size() > LARGEST_BYTES || SystemClock.elapsedRealtime() > deadline) return null;
            }
        }
        return bytes.toByteArray();
    }
}
