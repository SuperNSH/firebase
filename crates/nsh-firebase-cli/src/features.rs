use anyhow::{Result, bail};

pub(crate) const NATIVE: &str = "nsh-firebase-native";
pub(crate) const DEFAULT: &[&str] = &[
    "analytics",
    "app-check",
    "crashlytics",
    "messaging",
    "remote-config",
];

const ALWAYS: &[&str] = &[
    "com.google.android.gms:play-services-base:18.10.1",
    "com.google.firebase:firebase-installations:20.0.0",
];

pub(crate) const CRASHLYTICS_NDK: &str = "com.google.firebase:firebase-crashlytics-ndk:21.0.1";

const LIBRARIES: &[(&str, &[&str])] = &[
    (
        "analytics",
        &["com.google.firebase:firebase-analytics:24.0.0"],
    ),
    (
        "app-check",
        &[
            "com.google.firebase:firebase-appcheck:20.0.0",
            "com.google.firebase:firebase-appcheck-debug:20.0.0",
            "com.google.firebase:firebase-appcheck-playintegrity:20.0.0",
            "com.google.firebase:firebase-appcheck-recaptcha:20.0.0",
        ],
    ),
    (
        "app-distribution",
        &["com.google.firebase:firebase-appdistribution-api:16.0.0-beta21"],
    ),
    ("auth-session", &[]),
    (
        "auth-ui",
        &[
            "androidx.credentials:credentials:1.5.0",
            "androidx.credentials:credentials-play-services-auth:1.5.0",
            "com.google.android.gms:play-services-games-v2:22.1.0",
            "com.google.android.libraries.identity.googleid:googleid:1.1.1",
        ],
    ),
    (
        "crashlytics",
        &[
            "com.google.firebase:firebase-crashlytics:21.0.1",
            CRASHLYTICS_NDK,
        ],
    ),
    (
        "in-app-messaging",
        &["com.google.firebase:firebase-inappmessaging:23.0.0"],
    ),
    (
        "messaging",
        &["com.google.firebase:firebase-messaging:26.0.1"],
    ),
    ("perf", &["com.google.firebase:firebase-perf:23.0.1"]),
    ("phone-auth", &["com.google.firebase:firebase-auth:25.0.0"]),
    (
        "phone-number-verification",
        &["com.google.firebase:firebase-pnv:17.0.0"],
    ),
    (
        "remote-config",
        &["com.google.firebase:firebase-config:24.0.1"],
    ),
    ("secure-store", &[]),
];

pub(crate) fn validate<'a>(names: impl IntoIterator<Item = &'a String>) -> Result<()> {
    for name in names {
        if !LIBRARIES.iter().any(|(known, _)| known == name) {
            let known: Vec<&str> = LIBRARIES.iter().map(|(known, _)| *known).collect();
            bail!(
                "{NATIVE} has no feature `{name}`; it has {}",
                known.join(", ")
            );
        }
    }
    Ok(())
}

pub(crate) fn libraries(features: &[String], crashlytics_ndk: bool) -> Vec<&'static str> {
    let chosen = LIBRARIES
        .iter()
        .filter(|(feature, _)| features.iter().any(|name| name == feature))
        .flat_map(|(_, libraries)| *libraries);
    ALWAYS
        .iter()
        .chain(chosen)
        .copied()
        .filter(|library| crashlytics_ndk || *library != CRASHLYTICS_NDK)
        .collect()
}

pub(crate) fn module(library: &str) -> &str {
    library
        .rsplit_once(':')
        .map_or(library, |(module, _)| module)
}

pub(crate) fn is_managed(library: &str) -> bool {
    let known = LIBRARIES.iter().flat_map(|(_, libraries)| *libraries);
    ALWAYS
        .iter()
        .chain(known)
        .any(|known| module(known) == module(library))
}
