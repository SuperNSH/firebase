use crate::{
    error::FirebaseError,
    tiered::default_host,
    wire::call,
    wire_gen::{
        CoreIsRunningInTestLab, CoreMakePlayServicesAvailable, CoreMakePlayServicesAvailableReply,
        CorePlayServices, CorePlayServicesReply, Empty,
    },
};

pub use nsh_core::{cache_dir, data_dir};

pub async fn is_running_in_test_lab() -> Result<bool, FirebaseError> {
    if cfg!(not(target_os = "android")) {
        return Ok(false);
    }
    let reply = call::<CoreIsRunningInTestLab>(&*default_host(), &Empty::default()).await?;
    Ok(reply.value)
}

pub async fn play_services_availability() -> Result<CorePlayServicesReply, FirebaseError> {
    call::<CorePlayServices>(&*default_host(), &Empty::default()).await
}

pub async fn make_play_services_available()
-> Result<CoreMakePlayServicesAvailableReply, FirebaseError> {
    call::<CoreMakePlayServicesAvailable>(&*default_host(), &Empty::default()).await
}
