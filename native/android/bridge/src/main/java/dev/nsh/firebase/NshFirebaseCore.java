package dev.nsh.firebase;

import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import com.google.android.gms.common.ConnectionResult;
import com.google.android.gms.common.GoogleApiAvailability;
import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;

import dev.nsh.firebase.inappmessaging.InAppMessagingHandlers;

import org.json.JSONException;
import org.json.JSONObject;

import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

public final class NshFirebaseCore {
    static final String SDK_VERSION = "35.1.0";

    private NshFirebaseCore() {}

    static void requireApp(Context context) {
        if (FirebaseApp.getApps(context).isEmpty()) throw notConfigured();
    }

    public static FirebaseApp app(String name) {
        try {
            return name == null ? FirebaseApp.getInstance() : FirebaseApp.getInstance(name);
        } catch (IllegalStateException missing) {
            throw notConfigured();
        }
    }

    private static NshFirebaseException notConfigured() {
        return new NshFirebaseException("core/not-configured", "Firebase is not configured: call initializeApp first");
    }

    static void capabilities(Context context, JSONObject args, NshFirebaseReply reply) throws JSONException {
        reply.resolve(Wire.coreCapabilitiesReply(Wire.PROTOCOL, "android", SDK_VERSION,
                NshFirebaseBridge.productList(), NshFirebaseBridge.featureList(), context.getPackageName(),
                signingSha1(context), !FirebaseApp.getApps(context).isEmpty()));
    }

    @SuppressWarnings("deprecation")
    static String signingSha1(Context context) {
        try {
            PackageManager packages = context.getPackageManager();
            Signature[] signatures;
            if (Build.VERSION.SDK_INT >= 28) {
                PackageInfo info = packages.getPackageInfo(
                        context.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
                signatures = info.signingInfo == null ? null : info.signingInfo.getApkContentsSigners();
            } else {
                signatures = packages.getPackageInfo(
                        context.getPackageName(), PackageManager.GET_SIGNATURES).signatures;
            }
            if (signatures == null || signatures.length == 0) return null;
            StringBuilder hex = new StringBuilder();
            for (byte part : MessageDigest.getInstance("SHA-1").digest(signatures[0].toByteArray())) {
                hex.append(String.format("%02X", part));
            }
            return hex.toString();
        } catch (PackageManager.NameNotFoundException | NoSuchAlgorithmException unknown) {
            return null;
        }
    }

    static void configure(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.CoreConfigureArgs args = new Wire.CoreConfigureArgs(json);
        String appId = text(args.options, "appId");
        String apiKey = text(args.options, "apiKey");
        String projectId = text(args.options, "projectId");
        if (appId == null || apiKey == null || projectId == null) {
            reply.fail("core/invalid-argument", "configure needs apiKey, appId and projectId");
            return;
        }
        String name = args.app == null ? FirebaseApp.DEFAULT_APP_NAME : args.app;
        FirebaseApp running = running(context, name);
        if (running == null) {
            FirebaseOptions options = new FirebaseOptions.Builder()
                    .setApplicationId(appId)
                    .setApiKey(apiKey)
                    .setProjectId(projectId)
                    .setGcmSenderId(text(args.options, "messagingSenderId"))
                    .setStorageBucket(text(args.options, "storageBucket"))
                    .setDatabaseUrl(text(args.options, "databaseURL"))
                    .build();
            FirebaseApp.initializeApp(context, options, name);
        } else {
            FirebaseOptions current = running.getOptions();
            if (!appId.equals(current.getApplicationId())
                    || !apiKey.equals(current.getApiKey())
                    || !projectId.equals(current.getProjectId())) {
                reply.fail("core/config-mismatch", "Firebase is already configured for another app");
                return;
            }
        }
        installMessageDisplay(context);
        reply.resolve(Wire.coreConfigureReply(true));
    }

    static void installMessageDisplay(Context context) {
        if (!NshFirebaseHandlers.isPresent("com.google.firebase.inappmessaging.FirebaseInAppMessaging")
                || running(context, FirebaseApp.DEFAULT_APP_NAME) == null) {
            return;
        }
        try {
            InAppMessagingHandlers.install();
        } catch (RuntimeException | LinkageError unavailable) {
            Log.w("nsh-firebase", "the in-app message display was not installed", unavailable);
        }
    }

    private static FirebaseApp running(Context context, String name) {
        for (FirebaseApp app : FirebaseApp.getApps(context)) {
            if (app.getName().equals(name)) return app;
        }
        return null;
    }

    private static String text(JSONObject object, String key) {
        String value = object.isNull(key) ? "" : object.optString(key);
        return value.isEmpty() ? null : value;
    }

    static void setAutomaticDataCollectionEnabled(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.CoreSetAutomaticDataCollectionEnabledArgs args =
                new Wire.CoreSetAutomaticDataCollectionEnabledArgs(json);
        app(args.app).setDataCollectionDefaultEnabled(args.enabled);
        reply.resolve();
    }

    private static JSONObject playServices(Context context) throws JSONException {
        GoogleApiAvailability play = GoogleApiAvailability.getInstance();
        int status = play.isGooglePlayServicesAvailable(context);
        return Wire.corePlayServicesReply(
                status, status == ConnectionResult.SUCCESS, play.isUserResolvableError(status));
    }

    static void playServices(Context context, JSONObject args, NshFirebaseReply reply) throws JSONException {
        reply.resolve(playServices(context));
    }

    static void makePlayServicesAvailable(Context context, JSONObject args, NshFirebaseReply reply)
            throws JSONException {
        JSONObject state = playServices(context);
        if (state.getBoolean("available")) {
            reply.resolve(state);
            return;
        }
        Activity activity = NshFirebaseActivities.current();
        if (activity == null || !state.getBoolean("resolvable")) {
            reply.fail("core/unavailable", "Google Play services cannot be made available here");
            return;
        }
        NshFirebaseTasks.answer(GoogleApiAvailability.getInstance().makeGooglePlayServicesAvailable(activity),
                reply, error -> "core/unavailable", done -> playServices(context));
    }

    static void isRunningInTestLab(Context context, JSONObject args, NshFirebaseReply reply) throws JSONException {
        reply.resolve(Wire.coreIsRunningInTestLabReply(
                "true".equals(Settings.System.getString(context.getContentResolver(), "firebase.test.lab"))));
    }
}
