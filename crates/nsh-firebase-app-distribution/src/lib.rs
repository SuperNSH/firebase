use nsh_firebase_core::{
    FirebaseError,
    tiered::default_host,
    wire::{WireCall, call},
    wire_gen::{
        AppDistributionCheckForUpdate, AppDistributionIsTesterSignedIn,
        AppDistributionSignInTester, AppDistributionSignOutTester,
        AppDistributionUpdateIfNewReleaseAvailable, Empty,
    },
};

pub use nsh_firebase_core::wire_gen::AppRelease as AppDistributionRelease;

#[derive(Debug, Clone, Copy, Default)]
pub struct AppDistribution;

pub fn get_app_distribution() -> AppDistribution {
    AppDistribution
}

async fn send<C: WireCall<Args = Empty>>() -> Result<C::Reply, FirebaseError> {
    call::<C>(&*default_host(), &Empty::default()).await
}

impl AppDistribution {
    pub fn is_supported(&self) -> bool {
        default_host()
            .capabilities()
            .is_some_and(|capabilities| capabilities.lists(AppDistributionCheckForUpdate::NAME))
    }

    pub async fn is_tester_signed_in(&self) -> Result<bool, FirebaseError> {
        Ok(send::<AppDistributionIsTesterSignedIn>().await?.signed_in)
    }

    pub async fn sign_in_tester(&self) -> Result<(), FirebaseError> {
        send::<AppDistributionSignInTester>().await?;
        Ok(())
    }

    pub async fn sign_out_tester(&self) -> Result<(), FirebaseError> {
        send::<AppDistributionSignOutTester>().await?;
        Ok(())
    }

    pub async fn check_for_update(&self) -> Result<Option<AppDistributionRelease>, FirebaseError> {
        Ok(send::<AppDistributionCheckForUpdate>().await?.release)
    }

    pub async fn update_if_new_release_available(&self) -> Result<(), FirebaseError> {
        send::<AppDistributionUpdateIfNewReleaseAvailable>().await?;
        Ok(())
    }
}
