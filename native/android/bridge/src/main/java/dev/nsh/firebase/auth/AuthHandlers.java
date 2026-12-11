package dev.nsh.firebase.auth;

import android.content.Context;

import dev.nsh.firebase.NshFirebaseHandlers;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

public final class AuthHandlers {
    static final String PHONE_AUTH = "com.google.firebase.auth.PhoneAuthProvider";
    static final String CREDENTIALS = "androidx.credentials.CredentialManager";
    static final String GOOGLE_ID = "com.google.android.libraries.identity.googleid.GetGoogleIdOption";
    static final String PLAY_GAMES = "com.google.android.gms.games.PlayGamesSdk";

    private AuthHandlers() {}

    public static List<String> features() {
        List<String> names = new ArrayList<>();
        if (NshFirebaseHandlers.isPresent(CREDENTIALS)) names.add("auth-ui");
        if (NshFirebaseHandlers.isPresent(PHONE_AUTH)) names.add("phone-auth");
        return names;
    }

    public static void handle(Context context, String name, JSONObject args, NshFirebaseReply reply)
            throws JSONException {
        switch (name) {
            case Wire.AUTH_VERIFY_PHONE:
                if (!present(reply, PHONE_AUTH)) return;
                PhoneVerification.verify(context, new Wire.AuthVerifyPhoneArgs(args), reply);
                return;
            case Wire.AUTH_GOOGLE_SIGN_IN:
                if (!present(reply, CREDENTIALS) || !present(reply, GOOGLE_ID)) return;
                GoogleSignIn.signIn(new Wire.AuthGoogleSignInArgs(args), reply);
                return;
            case Wire.AUTH_PLAY_GAMES:
                if (!present(reply, PLAY_GAMES)) return;
                PlayGamesSignIn.signIn(new Wire.AuthPlayGamesArgs(args), reply);
                return;
            default:
                reply.fail("core/unavailable", name + " is answered by the Rust module, not the bridge");
        }
    }

    private static boolean present(NshFirebaseReply reply, String sdkClass) {
        if (NshFirebaseHandlers.isPresent(sdkClass)) return true;
        reply.fail("core/unavailable", "this build carries no SDK for native sign-in");
        return false;
    }
}
