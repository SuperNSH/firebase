package dev.nsh.firebase.remoteconfig;

import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.remoteconfig.ConfigUpdate;
import com.google.firebase.remoteconfig.ConfigUpdateListener;
import com.google.firebase.remoteconfig.ConfigUpdateListenerRegistration;
import com.google.firebase.remoteconfig.CustomSignals;
import com.google.firebase.remoteconfig.FirebaseRemoteConfig;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigException;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigFetchThrottledException;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigInfo;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigServerException;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigSettings;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigValue;

import dev.nsh.firebase.NshFirebaseCore;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseJson;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.net.SocketTimeoutException;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.TimeoutException;

public final class RemoteConfigHandlers {
    private static final Map<String, JSONObject> defaults = new HashMap<>();
    private static final Map<String, ConfigUpdateListenerRegistration> updates = new HashMap<>();

    private RemoteConfigHandlers() {}

    private static FirebaseRemoteConfig config(String name) {
        return name == null
                ? FirebaseRemoteConfig.getInstance()
                : FirebaseRemoteConfig.getInstance(NshFirebaseCore.app(name));
    }

    private static String key(String name) {
        return name == null ? FirebaseApp.DEFAULT_APP_NAME : name;
    }

    public static void setDefaults(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String app = new Wire.RemoteConfigSetDefaultsArgs(json).app;
        JSONObject given = json.getJSONObject("map");
        Map<String, Object> values = new HashMap<>();
        for (Map.Entry<String, Object> entry : NshFirebaseJson.toMap(given).entrySet()) {
            Object value = NshFirebaseJson.wholeNumber(entry.getValue());
            if (value instanceof String || value instanceof Number || value instanceof Boolean) {
                values.put(entry.getKey(), value);
            }
        }
        NshFirebaseTasks.answer(config(app).setDefaultsAsync(values), reply,
                RemoteConfigHandlers::failureCode, done -> {
                    defaults.put(key(app), given);
                    return new JSONObject();
                });
    }

    public static void setDefaultsFromResource(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        Wire.RemoteConfigSetDefaultsFromResourceArgs args = new Wire.RemoteConfigSetDefaultsFromResourceArgs(json);
        int resource = context.getResources().getIdentifier(args.name, "xml", context.getPackageName());
        if (resource == 0) {
            reply.fail("core/invalid-argument", "the app has no XML resource of that name");
            return;
        }
        NshFirebaseTasks.answer(config(args.app).setDefaultsAsync(resource), reply,
                RemoteConfigHandlers::failureCode, done -> {
                    defaults.remove(key(args.app));
                    return new JSONObject();
                });
    }

    public static void getDefaults(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String app = new Wire.RemoteConfigGetDefaultsArgs(json).app;
        JSONObject given = defaults.get(key(app));
        if (given == null) {
            given = new JSONObject();
            for (Map.Entry<String, FirebaseRemoteConfigValue> entry : config(app).getAll().entrySet()) {
                if (entry.getValue().getSource() == FirebaseRemoteConfig.VALUE_SOURCE_DEFAULT) {
                    given.put(entry.getKey(), entry.getValue().asString());
                }
            }
        }
        reply.resolve(given);
    }

    public static void get(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.RemoteConfigGetArgs args = new Wire.RemoteConfigGetArgs(json);
        FirebaseRemoteConfigValue value = config(args.app).getValue(args.key);
        boolean unset = value.getSource() == FirebaseRemoteConfig.VALUE_SOURCE_STATIC;
        reply.resolve(Wire.remoteConfigGetReply(unset ? null : value.asString(), sourceName(value.getSource())));
    }

    public static void getAll(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        JSONObject values = new JSONObject();
        String app = new Wire.RemoteConfigGetAllArgs(json).app;
        for (Map.Entry<String, FirebaseRemoteConfigValue> entry : config(app).getAll().entrySet()) {
            values.put(entry.getKey(), new JSONObject()
                    .put("value", entry.getValue().asString())
                    .put("source", sourceName(entry.getValue().getSource())));
        }
        reply.resolve(Wire.remoteConfigGetAllReply(values));
    }

    private static String sourceName(int source) {
        if (source == FirebaseRemoteConfig.VALUE_SOURCE_REMOTE) return "remote";
        return source == FirebaseRemoteConfig.VALUE_SOURCE_DEFAULT ? "default" : "static";
    }

    public static void configure(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.RemoteConfigConfigureArgs args = new Wire.RemoteConfigConfigureArgs(json);
        FirebaseRemoteConfig config = config(args.app);
        FirebaseRemoteConfigSettings current = config.getInfo().getConfigSettings();
        FirebaseRemoteConfigSettings settings = new FirebaseRemoteConfigSettings.Builder()
                .setMinimumFetchIntervalInSeconds(args.minimumFetchIntervalMs == null
                        ? current.getMinimumFetchIntervalInSeconds() : args.minimumFetchIntervalMs / 1000)
                .setFetchTimeoutInSeconds(args.fetchTimeoutMs == null
                        ? current.getFetchTimeoutInSeconds() : args.fetchTimeoutMs / 1000)
                .build();
        NshFirebaseTasks.finish(config.setConfigSettingsAsync(settings), reply, RemoteConfigHandlers::failureCode);
    }

    public static void fetch(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.RemoteConfigFetchArgs args = new Wire.RemoteConfigFetchArgs(json);
        FirebaseRemoteConfig config = config(args.app);
        NshFirebaseTasks.answer(args.expirationSeconds == null ? config.fetch() : config.fetch(args.expirationSeconds),
                reply, RemoteConfigHandlers::failureCode, done -> Wire.remoteConfigFetchReply(
                        fetchStatusName(config.getInfo().getLastFetchStatus()), fetchTime(config.getInfo())));
    }

    public static void activate(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        NshFirebaseTasks.answer(config(new Wire.RemoteConfigActivateArgs(json).app).activate(), reply,
                RemoteConfigHandlers::failureCode, Wire::remoteConfigActivateReply);
    }

    public static void fetchAndActivate(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        FirebaseRemoteConfig config = config(new Wire.RemoteConfigFetchAndActivateArgs(json).app);
        NshFirebaseTasks.answer(config.fetchAndActivate(), reply, RemoteConfigHandlers::failureCode,
                activated -> Wire.remoteConfigFetchAndActivateReply(activated,
                        fetchStatusName(config.getInfo().getLastFetchStatus()), fetchTime(config.getInfo())));
    }

    public static void ensureInitialized(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        NshFirebaseTasks.finish(config(new Wire.RemoteConfigEnsureInitializedArgs(json).app).ensureInitialized(),
                reply, RemoteConfigHandlers::failureCode);
    }

    public static void info(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        FirebaseRemoteConfigInfo info = config(new Wire.RemoteConfigInfoArgs(json).app).getInfo();
        reply.resolve(Wire.remoteConfigInfoReply(fetchStatusName(info.getLastFetchStatus()), fetchTime(info)));
    }

    public static void reset(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String app = new Wire.RemoteConfigResetArgs(json).app;
        NshFirebaseTasks.answer(config(app).reset(), reply, RemoteConfigHandlers::failureCode, done -> {
            defaults.remove(key(app));
            return new JSONObject();
        });
    }

    public static void setCustomSignals(Context context, JSONObject json, NshFirebaseReply reply)
            throws JSONException {
        String app = new Wire.RemoteConfigSetCustomSignalsArgs(json).app;
        CustomSignals.Builder signals = new CustomSignals.Builder();
        for (Map.Entry<String, Object> entry : NshFirebaseJson.toMap(json.getJSONObject("signals")).entrySet()) {
            Object value = NshFirebaseJson.wholeNumber(entry.getValue());
            if (value == null) signals.put(entry.getKey(), null);
            else if (value instanceof String) signals.put(entry.getKey(), (String) value);
            else if (value instanceof Long) signals.put(entry.getKey(), (Long) value);
            else if (value instanceof Number) signals.put(entry.getKey(), ((Number) value).doubleValue());
            else throw new IllegalArgumentException("a custom signal is a string or a number");
        }
        NshFirebaseTasks.finish(config(app).setCustomSignals(signals.build()), reply,
                RemoteConfigHandlers::failureCode);
    }

    public static void startUpdates(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        String app = new Wire.RemoteConfigStartUpdatesArgs(json).app;
        String name = key(app);
        if (!updates.containsKey(name)) updates.put(name, config(app).addOnConfigUpdateListener(new Updates(name)));
        reply.resolve();
    }

    public static void stopUpdates(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        ConfigUpdateListenerRegistration registration =
                updates.remove(key(new Wire.RemoteConfigStopUpdatesArgs(json).app));
        if (registration != null) registration.remove();
        reply.resolve();
    }

    private static final class Updates implements ConfigUpdateListener {
        private final String app;

        Updates(String app) {
            this.app = app;
        }

        @Override
        public void onUpdate(ConfigUpdate update) {
            try {
                NshFirebaseEvents.emit(Wire.EVENT_REMOTE_CONFIG_UPDATED, new JSONObject()
                        .put("app", app).put("keys", new JSONArray(update.getUpdatedKeys())));
            } catch (JSONException impossible) {
                throw new AssertionError(impossible);
            }
        }

        @Override
        public void onError(FirebaseRemoteConfigException error) {
            try {
                NshFirebaseEvents.emit(Wire.EVENT_REMOTE_CONFIG_UPDATE_ERROR, new JSONObject()
                        .put("app", app).put("code", updateCode(error))
                        .put("message", "the Remote Config update stream failed: " + error.getCode().name()));
            } catch (JSONException impossible) {
                throw new AssertionError(impossible);
            }
        }
    }

    private static String updateCode(FirebaseRemoteConfigException error) {
        switch (error.getCode().name()) {
            case "CONFIG_UPDATE_MESSAGE_INVALID": return "remote-config/message-invalid";
            case "CONFIG_UPDATE_NOT_FETCHED": return "remote-config/not-fetched";
            default: return "remote-config/stream-error";
        }
    }

    private static String failureCode(Throwable error) {
        for (Throwable cause = error; cause != null; cause = cause.getCause()) {
            if (cause instanceof FirebaseRemoteConfigFetchThrottledException) return "remote-config/throttled";
            if (cause instanceof SocketTimeoutException || cause instanceof TimeoutException) {
                return "remote-config/fetch-timeout";
            }
            if (cause instanceof FirebaseRemoteConfigServerException) {
                int status = ((FirebaseRemoteConfigServerException) cause).getHttpStatusCode();
                if (status == 401 || status == 403) return "remote-config/forbidden";
                if (status == 429) return "remote-config/throttled";
            }
        }
        return "remote-config/fetch-failed";
    }

    private static Long fetchTime(FirebaseRemoteConfigInfo info) {
        return info.getFetchTimeMillis() > 0 ? info.getFetchTimeMillis() : null;
    }

    public static String fetchStatusName(int status) {
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_SUCCESS) return "success";
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_FAILURE) return "failure";
        if (status == FirebaseRemoteConfig.LAST_FETCH_STATUS_THROTTLED) return "throttled";
        return "no_fetch_yet";
    }
}
