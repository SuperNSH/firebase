package dev.nsh.firebase.auth;

import android.app.Activity;
import android.content.Context;

import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseException;
import com.google.firebase.FirebaseNetworkException;
import com.google.firebase.FirebaseTooManyRequestsException;
import com.google.firebase.auth.FirebaseAuth;
import com.google.firebase.auth.FirebaseAuthException;
import com.google.firebase.auth.FirebaseAuthSettings;
import com.google.firebase.auth.PhoneAuthCredential;
import com.google.firebase.auth.PhoneAuthOptions;
import com.google.firebase.auth.PhoneAuthProvider;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseCore;
import dev.nsh.firebase.NshFirebaseEvents;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;

final class PhoneVerification {
    // why: PhoneAuthOptions refuses a timeout above two minutes.
    private static final long LONGEST_TIMEOUT_MS = 120_000;
    private static final Map<String, PhoneAuthProvider.ForceResendingToken> RESEND_TOKENS =
            new ConcurrentHashMap<>();

    private PhoneVerification() {}

    static void verify(Context context, Wire.AuthVerifyPhoneArgs args, NshFirebaseReply reply) {
        if (FirebaseApp.getApps(context).isEmpty()) {
            reply.fail("core/not-configured", "Firebase is not configured; call initializeApp first");
            return;
        }
        FirebaseAuth auth = args.app == null || FirebaseApp.DEFAULT_APP_NAME.equals(args.app)
                ? FirebaseAuth.getInstance()
                : FirebaseAuth.getInstance(NshFirebaseCore.app(args.app));
        FirebaseAuthSettings settings = auth.getFirebaseAuthSettings();
        settings.forceRecaptchaFlowForTesting(Boolean.TRUE.equals(args.forceRecaptcha));
        if (args.testSmsCode != null) {
            settings.setAutoRetrievedSmsCodeForPhoneNumber(args.phoneNumber, args.testSmsCode);
        }
        long timeoutMs = args.timeoutMs == null || args.timeoutMs <= 0
                ? LONGEST_TIMEOUT_MS : Math.min(args.timeoutMs, LONGEST_TIMEOUT_MS);
        PhoneAuthOptions.Builder options = PhoneAuthOptions.newBuilder(auth)
                .setPhoneNumber(args.phoneNumber)
                .setTimeout(timeoutMs, TimeUnit.MILLISECONDS)
                .requireSmsValidation(true)
                .setCallbacks(new Callbacks(reply));
        Activity activity = NshFirebaseActivities.current();
        if (activity != null) options.setActivity(activity);
        PhoneAuthProvider.ForceResendingToken resend =
                args.resendToken == null ? null : RESEND_TOKENS.get(args.resendToken);
        if (resend != null) options.setForceResendingToken(resend);
        PhoneAuthProvider.verifyPhoneNumber(options.build());
    }

    private static final class Callbacks extends PhoneAuthProvider.OnVerificationStateChangedCallbacks {
        private final NshFirebaseReply reply;
        private String verificationId;
        private String retrievedCode;

        Callbacks(NshFirebaseReply reply) {
            this.reply = reply;
        }

        @Override
        public void onCodeSent(String verificationId, PhoneAuthProvider.ForceResendingToken token) {
            this.verificationId = verificationId;
            String resendToken = UUID.randomUUID().toString();
            RESEND_TOKENS.put(resendToken, token);
            try {
                reply.resolve(Wire.authVerifyPhoneReply(verificationId, resendToken));
            } catch (JSONException impossible) {
                reply.fail("core/host-error", impossible);
            }
            if (retrievedCode != null) retrieved(retrievedCode);
        }

        @Override
        public void onVerificationCompleted(PhoneAuthCredential credential) {
            String code = credential.getSmsCode();
            if (code == null) return;
            if (verificationId == null) {
                retrievedCode = code;
            } else {
                retrieved(code);
            }
        }

        @Override
        public void onVerificationFailed(FirebaseException error) {
            reply.fail(code(error), error);
        }

        @Override
        public void onCodeAutoRetrievalTimeOut(String verificationId) {
            emit(Wire.EVENT_AUTH_CODE_AUTO_RETRIEVAL_TIMEOUT, verificationId, null);
        }

        private void retrieved(String code) {
            emit(Wire.EVENT_AUTH_CODE_AUTO_RETRIEVED, verificationId, code);
        }
    }

    private static void emit(String event, String verificationId, String code) {
        try {
            JSONObject payload = new JSONObject().put("verificationId", verificationId);
            if (code != null) payload.put("code", code);
            NshFirebaseEvents.emit(event, payload);
        } catch (JSONException impossible) {
            throw new AssertionError(impossible);
        }
    }

    static String code(Throwable error) {
        if (error instanceof FirebaseTooManyRequestsException) return "auth/too-many-requests";
        if (error instanceof FirebaseNetworkException) return "core/network";
        if (!(error instanceof FirebaseAuthException)) return "auth/internal-error";
        switch (((FirebaseAuthException) error).getErrorCode()) {
            case "ERROR_INVALID_PHONE_NUMBER": return "auth/invalid-phone-number";
            case "ERROR_MISSING_PHONE_NUMBER": return "auth/missing-phone-number";
            case "ERROR_QUOTA_EXCEEDED": return "auth/quota-exceeded";
            case "ERROR_TOO_MANY_REQUESTS": return "auth/too-many-requests";
            case "ERROR_APP_NOT_AUTHORIZED": return "auth/app-not-authorized";
            case "ERROR_CAPTCHA_CHECK_FAILED": return "auth/captcha-check-failed";
            case "ERROR_WEB_CONTEXT_CANCELED": return "core/cancelled";
            default: return "auth/internal-error";
        }
    }
}
