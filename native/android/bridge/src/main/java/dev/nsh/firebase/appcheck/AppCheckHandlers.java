package dev.nsh.firebase.appcheck;

import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseTooManyRequestsException;
import com.google.firebase.appcheck.AppCheckProviderFactory;
import com.google.firebase.appcheck.AppCheckToken;
import com.google.firebase.appcheck.FirebaseAppCheck;
import com.google.firebase.appcheck.debug.DebugAppCheckProviderFactory;
import com.google.firebase.appcheck.debug.internal.DebugAppCheckProvider;
import com.google.firebase.appcheck.internal.DefaultFirebaseAppCheck;
import com.google.firebase.appcheck.playintegrity.PlayIntegrityAppCheckProviderFactory;
import com.google.firebase.appcheck.recaptcha.RecaptchaAppCheckProviderFactory;

import dev.nsh.firebase.NshFirebaseCore;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseException;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Collections;
import java.util.Map;
import java.util.Set;
import java.util.WeakHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;

public final class AppCheckHandlers {
    // why: the debug library may be left out of a release, and instanceof would then fail to load it.
    private static final String DEBUG_FACTORY =
            "com.google.firebase.appcheck.debug.DebugAppCheckProviderFactory";
    private static final Map<FirebaseAppCheck, AppCheckProviderFactory> replacedByDebug = new WeakHashMap<>();
    private static final Set<FirebaseAppCheck> watched = Collections.newSetFromMap(new WeakHashMap<>());

    private AppCheckHandlers() {}

    private static FirebaseAppCheck appCheck(String name) {
        return name == null
                ? FirebaseAppCheck.getInstance()
                : FirebaseAppCheck.getInstance(NshFirebaseCore.app(name));
    }

    private static void watch(FirebaseAppCheck appCheck, String name) {
        if (!watched.add(appCheck)) return;
        String app = name == null ? FirebaseApp.DEFAULT_APP_NAME : name;
        appCheck.addAppCheckListener(token -> tokenChanged(app, token));
    }

    private static void tokenChanged(String app, AppCheckToken token) {
        try {
            NshFirebaseEvents.emit(Wire.EVENT_APP_CHECK_TOKEN_CHANGED, new JSONObject()
                    .put("app", app).put("token", token.getToken()).put("expiresAtMs", token.getExpireTimeMillis()));
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }

    public static void activate(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.AppCheckActivateArgs args = new Wire.AppCheckActivateArgs(json);
        FirebaseAppCheck appCheck = appCheck(args.app);
        appCheck.installAppCheckProviderFactory(factory(args), args.autoRefresh);
        replacedByDebug.remove(appCheck);
        watch(appCheck, args.app);
        reply.resolve();
    }

    private static AppCheckProviderFactory factory(Wire.AppCheckActivateArgs args) {
        switch (args.provider) {
            case "debug":
                return args.debugToken == null
                        ? DebugAppCheckProviderFactory.getInstance() : debugFactory(args.debugToken);
            case "playIntegrity":
                return PlayIntegrityAppCheckProviderFactory.getInstance();
            case "recaptcha":
            case "recaptchaEnterprise":
                if (args.siteKey == null) {
                    throw new NshFirebaseException("core/invalid-argument", "a reCAPTCHA provider needs a siteKey");
                }
                return RecaptchaAppCheckProviderFactory.getInstance(args.siteKey);
            default:
                throw new NshFirebaseException(
                        "app-check/attestation-unsupported", "Android has no " + args.provider + " provider");
        }
    }

    private static AppCheckProviderFactory debugFactory(String token) {
        Executor executor = Executors.newCachedThreadPool();
        return app -> new DebugAppCheckProvider(app, () -> () -> token, executor, executor, executor);
    }

    public static void getToken(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.AppCheckGetTokenArgs args = new Wire.AppCheckGetTokenArgs(json);
        FirebaseAppCheck appCheck = appCheck(args.app);
        if (args.debug != null) useDebug(appCheck, args.debug);
        if (installed(appCheck) == null) {
            reply.fail("app-check/provider-not-ready", "no App Check provider is active: call activate first");
            return;
        }
        watch(appCheck, args.app);
        NshFirebaseTasks.answer(Boolean.TRUE.equals(args.limitedUse)
                        ? appCheck.getLimitedUseAppCheckToken()
                        : appCheck.getAppCheckToken(Boolean.TRUE.equals(args.forceRefresh)),
                reply, AppCheckHandlers::failureCode,
                token -> Wire.appCheckGetTokenReply(token.getToken(), token.getExpireTimeMillis()));
    }

    private static String failureCode(Throwable error) {
        return error instanceof FirebaseTooManyRequestsException ? "app-check/throttled" : "app-check/token-error";
    }

    public static void setAutoRefresh(Context context, JSONObject json, NshFirebaseReply reply) throws JSONException {
        Wire.AppCheckSetAutoRefreshArgs args = new Wire.AppCheckSetAutoRefreshArgs(json);
        appCheck(args.app).setTokenAutoRefreshEnabled(args.enabled);
        reply.resolve();
    }

    private static AppCheckProviderFactory installed(FirebaseAppCheck appCheck) {
        return ((DefaultFirebaseAppCheck) appCheck).getInstalledAppCheckProviderFactory();
    }

    public static void useDefault() {
        useDebug(FirebaseAppCheck.getInstance(), false);
    }

    private static void useDebug(FirebaseAppCheck appCheck, boolean debug) {
        AppCheckProviderFactory installed = installed(appCheck);
        boolean debugging = installed != null && installed.getClass().getName().equals(DEBUG_FACTORY);
        AppCheckProviderFactory wanted = null;
        if (debug && !debugging) {
            wanted = DebugAppCheckProviderFactory.getInstance();
            replacedByDebug.put(appCheck, installed);
        } else if (!debug && debugging) {
            wanted = replacedByDebug.remove(appCheck);
        } else if (installed == null) {
            wanted = PlayIntegrityAppCheckProviderFactory.getInstance();
        }
        if (wanted != null) appCheck.installAppCheckProviderFactory(wanted);
    }
}
