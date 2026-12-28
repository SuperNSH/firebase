package dev.nsh.firebase.appdistribution;

import com.google.firebase.appdistribution.AppDistributionRelease;
import com.google.firebase.appdistribution.FirebaseAppDistribution;
import com.google.firebase.appdistribution.FirebaseAppDistributionException;

import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.NshFirebaseTasks;
import dev.nsh.firebase.Wire;

import org.json.JSONException;
import org.json.JSONObject;

public final class AppDistributionHandlers {
    private AppDistributionHandlers() {}

    public static void handle(String name, NshFirebaseReply reply) throws JSONException {
        FirebaseAppDistribution distribution = FirebaseAppDistribution.getInstance();
        switch (name) {
            case Wire.APP_DISTRIBUTION_IS_TESTER_SIGNED_IN:
                reply.resolve(Wire.appDistributionIsTesterSignedInReply(distribution.isTesterSignedIn()));
                return;
            case Wire.APP_DISTRIBUTION_SIGN_IN_TESTER:
                NshFirebaseTasks.finish(distribution.signInTester(), reply,
                        error -> code(error, "app-distribution/tester-sign-in-error"));
                return;
            case Wire.APP_DISTRIBUTION_SIGN_OUT_TESTER:
                distribution.signOutTester();
                reply.resolve();
                return;
            case Wire.APP_DISTRIBUTION_CHECK_FOR_UPDATE:
                NshFirebaseTasks.answer(distribution.checkForNewRelease(), reply,
                        error -> code(error, "app-distribution/check-update-error"),
                        release -> Wire.appDistributionCheckForUpdateReply(release(release)));
                return;
            case Wire.APP_DISTRIBUTION_UPDATE_IF_NEW_RELEASE_AVAILABLE:
                NshFirebaseTasks.finish(distribution.updateIfNewReleaseAvailable(), reply,
                        error -> code(error, "app-distribution/check-update-error"));
                return;
            default:
                reply.fail("core/unavailable", "no native handler for " + name);
        }
    }

    private static JSONObject release(AppDistributionRelease release) throws JSONException {
        if (release == null) return null;
        // why: the Android SDK has no download address or expiry for a release.
        return new JSONObject()
                .put("displayVersion", release.getDisplayVersion())
                .put("buildVersion", String.valueOf(release.getVersionCode()))
                .putOpt("releaseNotes", release.getReleaseNotes())
                .put("downloadURL", "")
                .put("isExpired", false);
    }

    private static String code(Throwable error, String otherwise) {
        if (!(error instanceof FirebaseAppDistributionException)) return otherwise;
        switch (((FirebaseAppDistributionException) error).getErrorCode()) {
            case NOT_IMPLEMENTED: return "core/unavailable";
            case AUTHENTICATION_CANCELED:
            case INSTALLATION_CANCELED:
            case HOST_ACTIVITY_INTERRUPTED: return "core/cancelled";
            case NETWORK_FAILURE: return "core/network";
            case AUTHENTICATION_FAILURE: return "app-distribution/tester-sign-in-error";
            default: return otherwise;
        }
    }
}
