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
    private static final int LARGEST_SIDE = 2048;

    private MessageImage() {}

    static int sampleSize(int width, int height) {
        int size = 1;
        while (Math.max(width, height) / size > LARGEST_SIDE) size *= 2;
        return size;
    }

    static boolean worthShowingWithoutImage(boolean imageOnly, String title, String body) {
        return !imageOnly && (title != null || body != null);
    }

    static Bitmap fetch(String url) {
        HttpURLConnection connection = null;
        try {
            connection = (HttpURLConnection) new URL(url).openConnection();
            connection.setConnectTimeout(STEP_TIMEOUT_MS);
            connection.setReadTimeout(STEP_TIMEOUT_MS);
            byte[] bytes = read(connection);
            return bytes == null ? null : decode(bytes);
        } catch (IOException | RuntimeException unreadable) {
            return null;
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    private static Bitmap decode(byte[] bytes) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        options.inSampleSize = sampleSize(options.outWidth, options.outHeight);
        options.inJustDecodeBounds = false;
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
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
