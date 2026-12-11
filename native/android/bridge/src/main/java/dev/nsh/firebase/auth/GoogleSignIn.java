package dev.nsh.firebase.auth;

import android.app.Activity;
import android.os.Handler;
import android.os.Looper;

import androidx.credentials.Credential;
import androidx.credentials.CredentialManager;
import androidx.credentials.CredentialManagerCallback;
import androidx.credentials.CustomCredential;
import androidx.credentials.GetCredentialRequest;
import androidx.credentials.GetCredentialResponse;
import androidx.credentials.exceptions.GetCredentialCancellationException;
import androidx.credentials.exceptions.GetCredentialException;

import com.google.android.libraries.identity.googleid.GetGoogleIdOption;
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

import java.util.concurrent.Executor;

final class GoogleSignIn {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final Executor ON_MAIN = MAIN::post;

    private GoogleSignIn() {}

    static void signIn(Wire.AuthGoogleSignInArgs args, NshFirebaseReply reply) {
        Activity activity = NshFirebaseActivities.current();
        if (activity == null) {
            reply.fail("auth/internal-error", "no activity is on screen to show the account picker");
            return;
        }
        GetGoogleIdOption.Builder option = new GetGoogleIdOption.Builder()
                .setServerClientId(args.serverClientId)
                .setFilterByAuthorizedAccounts(false);
        if (args.nonce != null) option.setNonce(args.nonce);
        GetCredentialRequest request = new GetCredentialRequest.Builder()
                .addCredentialOption(option.build())
                .build();
        CredentialManager.create(activity).getCredentialAsync(activity, request, null, ON_MAIN,
                new CredentialManagerCallback<GetCredentialResponse, GetCredentialException>() {
                    @Override
                    public void onResult(GetCredentialResponse response) {
                        answer(response.getCredential(), reply);
                    }

                    @Override
                    public void onError(GetCredentialException error) {
                        if (error instanceof GetCredentialCancellationException) {
                            reply.fail("core/cancelled", "the user closed the account picker");
                        } else {
                            reply.fail("auth/internal-error", error);
                        }
                    }
                });
    }

    private static void answer(Credential credential, NshFirebaseReply reply) {
        if (!(credential instanceof CustomCredential)
                || !GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL.equals(credential.getType())) {
            reply.fail("auth/internal-error", "the account picker returned no Google ID token");
            return;
        }
        try {
            String idToken = GoogleIdTokenCredential.createFrom(credential.getData()).getIdToken();
            reply.resolve(Wire.authGoogleSignInReply(idToken));
        } catch (Exception unreadable) {
            reply.fail("auth/internal-error", unreadable);
        }
    }
}
