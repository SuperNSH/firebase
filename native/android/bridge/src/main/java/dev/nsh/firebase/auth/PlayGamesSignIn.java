package dev.nsh.firebase.auth;

import android.app.Activity;

import com.google.android.gms.games.GamesSignInClient;
import com.google.android.gms.games.PlayGames;
import com.google.android.gms.games.PlayGamesSdk;

import dev.nsh.firebase.NshFirebaseActivities;
import dev.nsh.firebase.NshFirebaseReply;
import dev.nsh.firebase.Wire;

final class PlayGamesSignIn {
    private PlayGamesSignIn() {}

    static void signIn(Wire.AuthPlayGamesArgs args, NshFirebaseReply reply) {
        Activity activity = NshFirebaseActivities.current();
        if (activity == null) {
            reply.fail("auth/internal-error", "no activity is on screen to sign in to Play Games");
            return;
        }
        PlayGamesSdk.initialize(activity.getApplicationContext());
        GamesSignInClient client = PlayGames.getGamesSignInClient(activity);
        client.isAuthenticated().addOnCompleteListener(checked -> {
            if (checked.isSuccessful() && checked.getResult().isAuthenticated()) {
                serverAuthCode(client, args, reply);
                return;
            }
            client.signIn().addOnCompleteListener(signedIn -> {
                if (signedIn.isSuccessful() && signedIn.getResult().isAuthenticated()) {
                    serverAuthCode(client, args, reply);
                } else {
                    reply.fail("core/cancelled", "the player did not sign in to Play Games");
                }
            });
        });
    }

    private static void serverAuthCode(GamesSignInClient client, Wire.AuthPlayGamesArgs args,
                                       NshFirebaseReply reply) {
        client.requestServerSideAccess(args.serverClientId, false).addOnCompleteListener(task -> {
            try {
                if (task.isSuccessful() && task.getResult() != null) {
                    reply.resolve(Wire.authPlayGamesReply(task.getResult()));
                } else {
                    reply.fail("auth/internal-error", task.getException());
                }
            } catch (Exception failed) {
                reply.fail("auth/internal-error", failed);
            }
        });
    }
}
