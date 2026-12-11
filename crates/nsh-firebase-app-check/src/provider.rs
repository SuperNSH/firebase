use std::{future::Future, rc::Rc};

use futures_util::future::{FutureExt, LocalBoxFuture};
use nsh_core::{platform::Os, prelude::try_os};
use nsh_firebase_core::FirebaseError;

#[derive(Clone, PartialEq, Eq)]
pub struct CustomToken {
    pub token: String,
    pub expire_time_millis: u64,
}

pub(crate) type CustomFuture = LocalBoxFuture<'static, Result<CustomToken, FirebaseError>>;

#[derive(Clone)]
pub struct CustomProvider(Rc<dyn Fn(bool) -> CustomFuture>);

impl CustomProvider {
    pub fn new<F>(get_token: impl Fn(bool) -> F + 'static) -> Self
    where
        F: Future<Output = Result<CustomToken, FirebaseError>> + 'static,
    {
        Self(Rc::new(move |limited_use| {
            get_token(limited_use).boxed_local()
        }))
    }

    pub(crate) fn get_token(&self, limited_use: bool) -> CustomFuture {
        (self.0)(limited_use)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attestation {
    AppAttest,
    DeviceCheck,
    AppAttestWithDeviceCheckFallback,
    PlayIntegrity,
}

impl Attestation {
    pub(crate) fn wire_name(self) -> &'static str {
        match self {
            Self::AppAttest => "deviceCheck",
            Self::DeviceCheck => "deviceCheck",
            Self::AppAttestWithDeviceCheckFallback => "appAttestWithDeviceCheckFallback",
            Self::PlayIntegrity => "playIntegrity",
        }
    }
}

#[derive(Clone)]
pub enum AppCheckProvider {
    Custom(CustomProvider),
    Debug { token: String },
    Native(Attestation),
    ReCaptchaV3 { site_key: String },
    ReCaptchaEnterprise { site_key: String },
    Platform(PlatformProvider),
}

impl std::fmt::Debug for AppCheckProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Custom(_) => "Custom",
            Self::Debug { .. } => "Debug",
            Self::Native(attestation) => attestation.wire_name(),
            Self::ReCaptchaV3 { .. } => "ReCaptchaV3",
            Self::ReCaptchaEnterprise { .. } => "ReCaptchaEnterprise",
            Self::Platform(_) => "Platform",
        })
    }
}

#[derive(Clone, Default)]
pub struct PlatformProvider {
    pub apple: Option<Box<AppCheckProvider>>,
    pub android: Option<Box<AppCheckProvider>>,
    pub web: Option<Box<AppCheckProvider>>,
    pub windows: Option<Box<AppCheckProvider>>,
    pub linux: Option<Box<AppCheckProvider>>,
}

impl PlatformProvider {
    fn on(&self, os: Os) -> Option<&AppCheckProvider> {
        match os {
            Os::Ios | Os::MacOs => self.apple.as_deref(),
            Os::Android => self.android.as_deref(),
            Os::Web => self.web.as_deref(),
            Os::Windows => self.linux.as_deref(),
            Os::Linux => self.linux.as_deref(),
        }
    }
}

pub(crate) fn resolve(provider: &AppCheckProvider) -> Option<AppCheckProvider> {
    resolve_on(provider, try_os())
}

fn resolve_on(provider: &AppCheckProvider, os: Option<Os>) -> Option<AppCheckProvider> {
    match provider {
        AppCheckProvider::Platform(platform) => resolve_on(platform.on(os?)?, os),
        other => Some(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_platform_provider_is_the_one_of_the_platform_it_runs_on() {
        let platform = AppCheckProvider::Platform(PlatformProvider {
            apple: Some(Box::new(AppCheckProvider::Native(Attestation::AppAttest))),
            windows: Some(Box::new(AppCheckProvider::Debug {
                token: "demo-nsh-fake-debug-token".to_owned(),
            })),
            ..PlatformProvider::default()
        });
        let on = |os| resolve_on(&platform, os).map(|provider| format!("{provider:?}"));
        assert_eq!(on(Some(Os::Ios)).as_deref(), Some("appAttest"));
        assert_eq!(on(Some(Os::MacOs)).as_deref(), Some("appAttest"));
        assert_eq!(on(Some(Os::Windows)).as_deref(), Some("Debug"));
        assert_eq!(on(Some(Os::Linux)), None);
        assert_eq!(on(None), None);
    }
}
