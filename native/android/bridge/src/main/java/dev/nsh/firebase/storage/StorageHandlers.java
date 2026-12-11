package dev.nsh.firebase.storage;

import android.content.ContentResolver;
import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.webkit.MimeTypeMap;

import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.UUID;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;

public final class StorageHandlers {
    private static final String COPIES = "nsh-firebase-copies";

    private static final class Io {
        static final Executor EXECUTOR = Executors.newSingleThreadExecutor();
    }

    private StorageHandlers() {}

    public static List<String> features() {
        return Collections.singletonList("files");
    }

    public static void copyUri(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        if (context == null) {
            reply.fail("core/unavailable", "there is no Android context to read the uri with");
            return;
        }
        Uri uri = Uri.parse(new Wire.StorageCopyUriArgs(json).uri);
        String scheme = uri.getScheme();
        if (!ContentResolver.SCHEME_CONTENT.equals(scheme) && !ContentResolver.SCHEME_FILE.equals(scheme)) {
            reply.fail("core/invalid-argument", "copyUri takes a content:// or file:// uri");
            return;
        }
        Context app = context.getApplicationContext() == null ? context : context.getApplicationContext();
        Handler main = new Handler(Looper.getMainLooper());
        Io.EXECUTOR.execute(() -> {
            try {
                JSONObject copied = copy(app, uri);
                main.post(() -> reply.resolve(copied));
            } catch (FileNotFoundException missing) {
                main.post(() -> reply.fail("storage/file-not-found", "there is no readable file at the uri"));
            } catch (Throwable failed) {
                main.post(() -> reply.fail("storage/unknown", failed));
            }
        });
    }

    private static JSONObject copy(Context context, Uri uri) throws IOException, JSONException {
        ContentResolver resolver = context.getContentResolver();
        String extension = MimeTypeMap.getFileExtensionFromUrl(uri.toString()).toLowerCase(Locale.ROOT);
        String type = resolver.getType(uri);
        if (type == null && !extension.isEmpty()) type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        String typed = type == null ? null : MimeTypeMap.getSingleton().getExtensionFromMimeType(type);
        if (typed != null) extension = typed;
        File directory = new File(context.getCacheDir(), COPIES);
        if (!directory.isDirectory() && !directory.mkdirs()) throw new IOException("no cache directory");
        File target = new File(directory, UUID.randomUUID() + (extension.isEmpty() ? "" : "." + extension));
        long size = 0;
        try (InputStream in = resolver.openInputStream(uri); OutputStream out = new FileOutputStream(target)) {
            if (in == null) throw new FileNotFoundException();
            byte[] buffer = new byte[64 * 1024];
            for (int read = in.read(buffer); read != -1; read = in.read(buffer)) {
                out.write(buffer, 0, read);
                size += read;
            }
        } catch (IOException | RuntimeException failed) {
            target.delete();
            throw failed;
        }
        return Wire.storageCopyUriReply(target.getAbsolutePath(), type, size);
    }
}
