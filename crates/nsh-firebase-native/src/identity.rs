#[derive(Clone, Default)]
pub(crate) struct Identity {
    pub(crate) application_id: Option<String>,
    pub(crate) signing_sha1: Option<String>,
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
pub(crate) fn current() -> Identity {
    let bundle = objc2_foundation::NSBundle::mainBundle();
    Identity {
        application_id: bundle.bundleIdentifier().map(|id| id.to_string()),
        signing_sha1: None,
    }
}

#[cfg(target_os = "android")]
pub(crate) fn current() -> Identity {
    crate::platform::identity()
}

#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
pub(crate) fn current() -> Identity {
    Identity::default()
}
