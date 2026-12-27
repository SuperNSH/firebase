use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
enum Kind {
    Bool,
    Text,
    Color,
    List,
}

#[derive(Clone, Copy)]
enum Android {
    Resource(&'static str),
    Metadata(&'static str),
}

struct Flag {
    key: &'static str,
    kind: Kind,
    apple: Option<&'static str>,
    android: Option<Android>,
}

const fn both(key: &'static str, apple: &'static str, android: Android) -> Flag {
    Flag {
        key,
        kind: Kind::Bool,
        apple: Some(apple),
        android: Some(android),
    }
}

const fn apple(key: &'static str, kind: Kind, apple: &'static str) -> Flag {
    Flag {
        key,
        kind,
        apple: Some(apple),
        android: None,
    }
}

const fn android(key: &'static str, kind: Kind, android: Android) -> Flag {
    Flag {
        key,
        kind,
        apple: None,
        android: Some(android),
    }
}

const FLAGS: &[Flag] = &[
    both(
        "analytics_auto_collection_enabled",
        "FIREBASE_ANALYTICS_COLLECTION_ENABLED",
        Android::Metadata("firebase_analytics_collection_enabled"),
    ),
    both(
        "analytics_collection_deactivated",
        "FIREBASE_ANALYTICS_COLLECTION_DEACTIVATED",
        Android::Resource("analytics_collection_deactivated"),
    ),
    both(
        "analytics_default_allow_ad_personalization_signals",
        "GOOGLE_ANALYTICS_DEFAULT_ALLOW_AD_PERSONALIZATION_SIGNALS",
        Android::Metadata("google_analytics_default_allow_ad_personalization_signals"),
    ),
    both(
        "analytics_default_allow_ad_storage",
        "GOOGLE_ANALYTICS_DEFAULT_ALLOW_AD_STORAGE",
        Android::Metadata("google_analytics_default_allow_ad_storage"),
    ),
    both(
        "analytics_default_allow_ad_user_data",
        "GOOGLE_ANALYTICS_DEFAULT_ALLOW_AD_USER_DATA",
        Android::Metadata("google_analytics_default_allow_ad_user_data"),
    ),
    both(
        "analytics_default_allow_analytics_storage",
        "GOOGLE_ANALYTICS_DEFAULT_ALLOW_ANALYTICS_STORAGE",
        Android::Metadata("google_analytics_default_allow_analytics_storage"),
    ),
    apple(
        "analytics_idfv_collection_enabled",
        Kind::Bool,
        "GOOGLE_ANALYTICS_IDFV_COLLECTION_ENABLED",
    ),
    apple(
        "app_check_token_auto_refresh",
        Kind::Bool,
        "FirebaseAppCheckTokenAutoRefreshEnabled",
    ),
    both(
        "app_data_collection_default_enabled",
        "FirebaseDataCollectionDefaultEnabled",
        Android::Resource("data_collection_default_enabled"),
    ),
    apple("app_log_level", Kind::Text, "NSHFirebaseLogLevel"),
    both(
        "crashlytics_auto_collection_enabled",
        "FirebaseCrashlyticsCollectionEnabled",
        Android::Metadata("firebase_crashlytics_collection_enabled"),
    ),
    android(
        "google_analytics_adid_collection_enabled",
        Kind::Bool,
        Android::Resource("analytics_adid_collection_enabled"),
    ),
    both(
        "google_analytics_automatic_screen_reporting_enabled",
        "FirebaseAutomaticScreenReportingEnabled",
        Android::Resource("analytics_automatic_screen_reporting_enabled"),
    ),
    apple(
        "google_analytics_registration_with_ad_network_enabled",
        Kind::Bool,
        "GOOGLE_ANALYTICS_REGISTRATION_WITH_AD_NETWORK_ENABLED",
    ),
    android(
        "google_analytics_ssaid_collection_enabled",
        Kind::Bool,
        Android::Resource("analytics_ssaid_collection_enabled"),
    ),
    both(
        "in_app_messaging_auto_collection_enabled",
        "FirebaseInAppMessagingAutomaticDataCollectionEnabled",
        Android::Metadata("firebase_inapp_messaging_auto_data_collection_enabled"),
    ),
    android(
        "messaging_android_notification_channel_id",
        Kind::Text,
        Android::Resource("messaging_notification_channel_id"),
    ),
    android(
        "messaging_android_notification_color",
        Kind::Color,
        Android::Resource("messaging_notification_color"),
    ),
    android(
        "messaging_android_notification_delegation_enabled",
        Kind::Bool,
        Android::Resource("messaging_notification_delegation_enabled"),
    ),
    android(
        "messaging_android_notification_delivery_metrics_export_enabled",
        Kind::Bool,
        Android::Resource("messaging_delivery_metrics_enabled"),
    ),
    both(
        "messaging_auto_init_enabled",
        "FirebaseMessagingAutoInitEnabled",
        Android::Metadata("firebase_messaging_auto_init_enabled"),
    ),
    both(
        "messaging_installation_id_enabled",
        "FirebaseMessagingInstallationIdEnabled",
        Android::Metadata("firebase_messaging_installation_id_enabled"),
    ),
    apple(
        "messaging_ios_auto_register_for_remote_messages",
        Kind::Bool,
        "NSHFirebaseMessagingAutoRegister",
    ),
    apple(
        "messaging_ios_foreground_presentation_options",
        Kind::List,
        "NSHFirebaseMessagingForegroundPresentation",
    ),
    both(
        "perf_auto_collection_enabled",
        "firebase_performance_collection_enabled",
        Android::Metadata("firebase_performance_collection_enabled"),
    ),
    both(
        "perf_collection_deactivated",
        "firebase_performance_collection_deactivated",
        Android::Resource("performance_collection_deactivated"),
    ),
    android(
        "play_games_app_id",
        Kind::Text,
        Android::Resource("play_games_app_id"),
    ),
];

const CRASHLYTICS_NDK: &str = "crashlytics_ndk_enabled";
const GAME_CENTER: &str = "game_center_enabled";
const MACOS_APPLE_SIGN_IN: &str = "macos_apple_sign_in";
const EMULATOR_REMAP: &str = "android_bypass_emulator_url_remap";

#[derive(Debug, Default)]
pub(crate) struct Flags {
    pub(crate) apple: Map<String, Value>,
    pub(crate) android: Vec<Resource>,
    pub(crate) metadata: Vec<String>,
    pub(crate) no_crashlytics_ndk: bool,
    pub(crate) game_center: bool,
    pub(crate) macos_apple_sign_in: bool,
    pub(crate) warnings: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Resource {
    pub(crate) kind: &'static str,
    pub(crate) name: String,
    pub(crate) value: String,
}

pub(crate) fn is_apple_key(key: &str) -> bool {
    FLAGS.iter().any(|flag| flag.apple == Some(key))
}

pub(crate) fn is_metadata(element: &str) -> bool {
    FLAGS.iter().any(|flag| match flag.android {
        Some(Android::Metadata(name)) => element.contains(&metadata_name(name)),
        _ => false,
    })
}

fn metadata_name(name: &str) -> String {
    format!(r#"android:name="{name}""#)
}

pub(crate) fn read(path: &Path) -> Result<Flags> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let Ok(config) = serde_json::from_str::<Value>(&text) else {
        bail!("{} is not JSON", path.display());
    };
    parse(&config).with_context(|| path.display().to_string())
}

fn parse(config: &Value) -> Result<Flags> {
    let mut flags = Flags::default();
    let Some(keys) = ["nsh-firebase", "react-native"]
        .iter()
        .find_map(|section| config.get(section))
    else {
        return Ok(flags);
    };
    let keys = keys
        .as_object()
        .context("the flags of firebase.json are not an object")?;
    for (key, value) in keys {
        if key == CRASHLYTICS_NDK {
            flags.no_crashlytics_ndk = value == &json!(false);
        } else if key == GAME_CENTER {
            flags.game_center = value == &json!(true);
        } else if key == MACOS_APPLE_SIGN_IN {
            flags.macos_apple_sign_in = value == &json!(true);
        } else if key == EMULATOR_REMAP {
            flags.warnings.push(format!(
                "{key} is ignored: pass keepLoopback to a connect emulator call instead"
            ));
        } else if let Some(flag) = FLAGS.iter().find(|flag| flag.key == key) {
            flag.write(value, &mut flags)?;
        } else {
            flags
                .warnings
                .push(format!("{key} is ignored: it does nothing in an NSH app"));
        }
    }
    Ok(flags)
}

impl Flag {
    fn write(&self, value: &Value, flags: &mut Flags) -> Result<()> {
        let key = self.key;
        let (kind, text) = match (self.kind, value) {
            (Kind::Bool, Value::Bool(on)) => ("bool", on.to_string()),
            (Kind::Text, Value::String(text)) => ("string", text.clone()),
            (Kind::Color, Value::String(color)) if is_color(color) => ("color", color.clone()),
            (Kind::List, Value::Array(list)) if list.iter().all(Value::is_string) => {
                ("array", String::new())
            }
            (Kind::Bool, _) => bail!("{key} is true or false"),
            (Kind::Text, _) => bail!("{key} is a string"),
            (Kind::Color, _) => bail!("{key} is a color: #RRGGBB, #AARRGGBB or @color/name"),
            (Kind::List, _) => bail!("{key} is a list of strings"),
        };
        if let Some(apple) = self.apple {
            flags.apple.insert(apple.to_owned(), value.clone());
        }
        match self.android {
            Some(Android::Resource(name)) => flags.android.push(Resource {
                kind,
                name: format!("nsh_firebase_{name}"),
                value: text,
            }),
            Some(Android::Metadata(name)) => {
                let name = metadata_name(name);
                flags
                    .metadata
                    .push(format!(r#"<meta-data {name} android:value="{text}"/>"#));
            }
            None => {}
        }
        Ok(())
    }
}

fn is_color(text: &str) -> bool {
    if let Some(name) = text.strip_prefix("@color/") {
        return name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    }
    text.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 6 | 8) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_becomes_a_plist_key_a_resource_and_metadata() {
        let flags = parse(&json!({ "react-native": {
            "analytics_auto_collection_enabled": false,
            "analytics_collection_deactivated": true,
            "messaging_android_notification_color": "#FF8800",
        }}))
        .unwrap();
        assert_eq!(
            flags.apple["FIREBASE_ANALYTICS_COLLECTION_ENABLED"],
            json!(false)
        );
        let names: Vec<_> = flags
            .android
            .iter()
            .map(|one| (one.kind, one.name.as_str(), one.value.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (
                    "bool",
                    "nsh_firebase_analytics_collection_deactivated",
                    "true"
                ),
                (
                    "color",
                    "nsh_firebase_messaging_notification_color",
                    "#FF8800"
                ),
            ]
        );
        assert_eq!(
            flags.metadata,
            [
                r#"<meta-data android:name="firebase_analytics_collection_enabled" android:value="false"/>"#
            ]
        );
        assert!(is_metadata(&flags.metadata[0]));
        assert!(!is_metadata(r#"<meta-data android:name="own"/>"#));
    }

    #[test]
    fn the_wrong_type_is_refused() {
        for (key, value) in [
            ("analytics_auto_collection_enabled", json!("yes")),
            ("app_log_level", json!(3)),
            ("messaging_android_notification_color", json!("orange")),
            ("messaging_ios_foreground_presentation_options", json!([1])),
        ] {
            let mut keys = Map::new();
            keys.insert(key.to_owned(), value);
            let error = parse(&json!({ "nsh-firebase": keys })).unwrap_err();
            assert!(error.to_string().contains(key), "{error}");
        }
    }

    #[test]
    fn a_react_native_only_key_warns() {
        let flags = parse(&json!({ "react-native": {
            "android_task_executor_maximum_pool_size": 10,
            "android_bypass_emulator_url_remap": true,
            "crashlytics_ndk_enabled": false,
        }}))
        .unwrap();
        assert_eq!(flags.warnings.len(), 2);
        assert!(flags.no_crashlytics_ndk);
        assert!(flags.apple.is_empty() && flags.android.is_empty());
    }
}
