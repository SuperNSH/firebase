use nsh_firebase_core::{
    FirebaseError, call, default_host,
    error::UNAVAILABLE,
    wire_gen::{AuthRecaptcha, AuthRecaptchaArgs, AuthRecaptchaReply},
};

use crate::{credentials::AuthCredential, providers::FederatedAuthProvider};

pub async fn recaptcha(args: &AuthRecaptchaArgs) -> Result<AuthRecaptchaReply, FirebaseError> {
    call::<AuthRecaptcha>(&*default_host(), args).await
}

pub(crate) async fn provider_credential(
    provider: &FederatedAuthProvider,
) -> Result<AuthCredential, FirebaseError> {
    Err(FirebaseError::new(
        UNAVAILABLE,
        format!(
            "this page cannot show the {} sign-in",
            provider.provider_id()
        ),
    ))
}
