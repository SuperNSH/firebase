package dev.nsh.firebase.installations;

import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.installations.FirebaseInstallations;

import dev.nsh.firebase.NshFirebaseCore;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.HashSet;
import java.util.Set;

public final class InstallationsHandlers {
    private static final String FAILED = "installations/request-failed";
    private static final Set<FirebaseInstallations> watched = new HashSet<>();

    private InstallationsHandlers() {}

    private static FirebaseInstallations installations(String name) {
        FirebaseInstallations installations = name == null
                ? FirebaseInstallations.getInstance()
                : FirebaseInstallations.getInstance(NshFirebaseCore.app(name));
        if (watched.add(installations)) {
            String app = name == null ? FirebaseApp.DEFAULT_APP_NAME : name;
            installations.registerFidListener(id -> idChanged(app, id));
        }
        return installations;
    }

    private static void idChanged(String app, String id) {
        try {
            NshFirebaseEvents.emit(Wire.EVENT_INSTALLATIONS_ID_CHANGED,
                    new JSONObject().put("app", app).put("id", id));
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }

    public static void getId(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        NshFirebaseTasks.answer(installations(new Wire.InstallationsGetIdArgs(json).app).getId(), reply,
                error -> FAILED, Wire::installationsGetIdReply);
    }

    public static void getToken(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.InstallationsGetTokenArgs args = new Wire.InstallationsGetTokenArgs(json);
        NshFirebaseTasks.answer(installations(args.app).getToken(Boolean.TRUE.equals(args.forceRefresh)), reply,
                error -> FAILED, result -> Wire.installationsGetTokenReply(result.getToken(),
                        (result.getTokenCreationTimestamp() + result.getTokenExpirationTimestamp()) * 1000));
    }

    public static void delete(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        NshFirebaseTasks.finish(installations(new Wire.InstallationsDeleteArgs(json).app).delete(), reply,
                error -> FAILED);
    }
}
