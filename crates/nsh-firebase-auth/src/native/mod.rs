use nsh_firebase_core::{
    FirebaseError, call, default_host,
    error::UNAVAILABLE,
    wire_gen::{
        AuthAppleSignIn, AuthAppleSignInArgs, AuthAppleSignInReply, AuthGameCenter,
        AuthGameCenterReply, AuthGoogleSignIn, AuthGoogleSignInArgs, AuthGoogleSignInReply,
        AuthOpenSession, AuthOpenSessionArgs, AuthOpenSessionReply, AuthPlayGames,
        AuthPlayGamesArgs, AuthPlayGamesReply, AuthSecureDelete, AuthSecureDeleteArgs,
        AuthSecureGet, AuthSecureGetArgs, AuthSecureSet, AuthSecureSetArgs, AuthVerifyPhone,
        AuthVerifyPhoneArgs, AuthVerifyPhoneReply, Empty,
    },
};

use crate::{credentials::AuthCredential, providers::FederatedAuthProvider};

pub async fn verify_phone(
    args: &AuthVerifyPhoneArgs,
) -> Result<AuthVerifyPhoneReply, FirebaseError> {
    call::<AuthVerifyPhone>(&*default_host(), args).await
}

pub async fn apple_sign_in(
    args: &AuthAppleSignInArgs,
) -> Result<AuthAppleSignInReply, FirebaseError> {
    call::<AuthAppleSignIn>(&*default_host(), args).await
}

pub async fn google_sign_in(
    args: &AuthGoogleSignInArgs,
) -> Result<AuthGoogleSignInReply, FirebaseError> {
    call::<AuthGoogleSignIn>(&*default_host(), args).await
}

pub async fn game_center_sign_in() -> Result<AuthGameCenterReply, FirebaseError> {
    call::<AuthGameCenter>(&*default_host(), &Empty {}).await
}

pub async fn play_games_sign_in(
    args: &AuthPlayGamesArgs,
) -> Result<AuthPlayGamesReply, FirebaseError> {
    call::<AuthPlayGames>(&*default_host(), args).await
}

pub async fn open_session(
    args: &AuthOpenSessionArgs,
) -> Result<AuthOpenSessionReply, FirebaseError> {
    call::<AuthOpenSession>(&*default_host(), args).await
}

pub async fn secure_get(key: &str) -> Result<Option<String>, FirebaseError> {
    let args = AuthSecureGetArgs {
        key: key.to_owned(),
    };
    Ok(call::<AuthSecureGet>(&*default_host(), &args).await?.value)
}

pub async fn secure_set(key: &str, value: &str) -> Result<(), FirebaseError> {
    let args = AuthSecureSetArgs {
        key: key.to_owned(),
        value: value.to_owned(),
    };
    call::<AuthSecureSet>(&*default_host(), &args).await?;
    Ok(())
}

pub async fn secure_delete(key: &str) -> Result<(), FirebaseError> {
    let args = AuthSecureDeleteArgs {
        key: key.to_owned(),
    };
    call::<AuthSecureDelete>(&*default_host(), &args).await?;
    Ok(())
}

pub(crate) async fn provider_credential(
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    Err(FirebaseError::new(
        UNAVAILABLE,
        format!(
            "this build cannot show the {} sign-in",
            provider.provider_id()
        ),
    ))
}
