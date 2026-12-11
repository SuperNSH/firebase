package dev.nsh.firebase.pnv;

import android.app.Activity;

import com.google.firebase.pnv.FirebasePhoneNumberVerification;
import com.google.firebase.pnv.FirebasePhoneNumberVerificationException;
import com.google.firebase.pnv.FirebasePnvStatusCodes;
import com.google.firebase.pnv.VerificationSupportResult;
import com.google.firebase.pnv.VerificationSupportStatus;
import com.google.firebase.pnv.VerifiedPhoneNumberTokenResult;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

final class PhoneNumberVerificationCalls {
    private PhoneNumberVerificationCalls() {}

    static void handle(String name, JSONObject json, NshFirebaseReply reply) throws JSONException {
        FirebasePhoneNumberVerification pnv = FirebasePhoneNumberVerification.getInstance();
        switch (name) {
            case Wire.PHONE_NUMBER_VERIFICATION_SUPPORT_INFO: {
                Long simSlot = new Wire.PhoneNumberVerificationSupportInfoArgs(json).simSlot;
                NshFirebaseTasks.answer(
                        simSlot == null ? pnv.getVerificationSupportInfo()
                                : pnv.getVerificationSupportInfo(simSlot.intValue()),
                        reply, PhoneNumberVerificationCalls::code, PhoneNumberVerificationCalls::support);
                return;
            }
            case Wire.PHONE_NUMBER_VERIFICATION_VERIFIED_NUMBER: {
                Activity activity = NshFirebaseActivities.current();
                if (activity == null) {
                    reply.fail("pnv/activity-context-required", "no activity is on screen to verify the number");
                    return;
                }
                NshFirebaseTasks.answer(pnv.getVerifiedPhoneNumber(activity), reply,
                        PhoneNumberVerificationCalls::code, PhoneNumberVerificationCalls::verified);
                return;
            }
            case Wire.PHONE_NUMBER_VERIFICATION_ENABLE_TEST_SESSION: {
                String token = new Wire.PhoneNumberVerificationEnableTestSessionArgs(json).token;
                try {
                    pnv.enableTestSession(token);
                    reply.resolve();
                } catch (Exception refused) {
                    reply.fail(code(refused), refused);
                }
                return;
            }
            case Wire.PHONE_NUMBER_VERIFICATION_DIGITAL_CREDENTIAL_PAYLOAD:
                NshFirebaseTasks.answer(
                        pnv.getDigitalCredentialPayload(
                                new Wire.PhoneNumberVerificationDigitalCredentialPayloadArgs(json).nonce),
                        reply, PhoneNumberVerificationCalls::code,
                        Wire::phoneNumberVerificationDigitalCredentialPayloadReply);
                return;
            case Wire.PHONE_NUMBER_VERIFICATION_EXCHANGE_CREDENTIAL:
                NshFirebaseTasks.answer(
                        pnv.exchangeCredentialResponseForPhoneNumber(
                                new Wire.PhoneNumberVerificationExchangeCredentialArgs(json).response),
                        reply, PhoneNumberVerificationCalls::code, PhoneNumberVerificationCalls::verified);
                return;
            default:
                reply.fail("core/unavailable", "no native handler for " + name);
        }
    }

    private static JSONObject support(List<VerificationSupportResult> results) throws JSONException {
        JSONArray wire = new JSONArray();
        if (results != null) {
            for (VerificationSupportResult result : results) {
                wire.put(new JSONObject()
                        .put("isSupported", result.isSupported())
                        .put("simSlot", result.getSimSlot())
                        .put("carrierId", result.getCarrierId() == null ? "" : result.getCarrierId())
                        .put("reason", reason(result.getReason())));
            }
        }
        return Wire.phoneNumberVerificationSupportInfoReply(wire);
    }

    private static String reason(int reason) {
        switch (reason) {
            case VerificationSupportStatus.CAPABLE: return "CAPABLE";
            case VerificationSupportStatus.INCAPABLE_DUE_TO_CARRIER_UNSUPPORTED:
                return "INCAPABLE_DUE_TO_CARRIER_UNSUPPORTED";
            case VerificationSupportStatus.INCAPABLE_DUE_TO_ANDROID_VERSION: return "INCAPABLE_DUE_TO_ANDROID_VERSION";
            case VerificationSupportStatus.INCAPABLE_DUE_TO_SIM_STATE: return "INCAPABLE_DUE_TO_SIM_STATE";
            default: return "CAPABILITY_STATUS_UNSPECIFIED";
        }
    }

    private static JSONObject verified(VerifiedPhoneNumberTokenResult result) throws JSONException {
        Map<String, Object> claims = result.getClaims();
        Object nonce = claims == null ? null : claims.get("nonce");
        // why: the token's exp and iat claims are JWT seconds; the wire carries epoch milliseconds.
        return Wire.phoneNumberVerificationVerifiedNumberReply(
                result.getPhoneNumber(), result.getToken(),
                TimeUnit.SECONDS.toMillis(result.getExpirationTimestamp()),
                TimeUnit.SECONDS.toMillis(result.getIssuedAtTimestamp()),
                nonce instanceof String ? (String) nonce : null,
                claims == null ? null : new JSONObject(claims));
    }

    private static String code(Throwable error) {
        Throwable cause = error;
        while (cause != null && !(cause instanceof FirebasePhoneNumberVerificationException)) {
            cause = cause.getCause() == cause ? null : cause.getCause();
        }
        if (cause == null) return "pnv/unknown";
        switch (((FirebasePhoneNumberVerificationException) cause).getErrorCode()) {
            case FirebasePnvStatusCodes.CARRIER_NOT_SUPPORTED: return "pnv/carrier-not-supported";
            case FirebasePnvStatusCodes.INVALID_DIGITAL_CREDENTIAL_RESPONSE:
                return "pnv/invalid-digital-credential-response";
            case FirebasePnvStatusCodes.INTEGRITY_CHECK_FAILED: return "pnv/integrity-check-failed";
            case FirebasePnvStatusCodes.PREFLIGHT_CHECK_FAILED: return "pnv/preflight-check-failed";
            case FirebasePnvStatusCodes.UNSUPPORTED_OPERATION: return "pnv/unsupported-operation";
            case FirebasePnvStatusCodes.CREDENTIAL_MANAGER_ERROR: return "pnv/credential-manager-error";
            case FirebasePnvStatusCodes.INVALID_TEST_NUMBER_ID: return "pnv/invalid-test-number-id";
            case FirebasePnvStatusCodes.TEST_SESSION_ALREADY_ENABLED: return "pnv/test-session-already-enabled";
            case FirebasePnvStatusCodes.ACTIVITY_CONTEXT_REQUIRED: return "pnv/activity-context-required";
            default: return "pnv/unknown";
        }
    }
}
