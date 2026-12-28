use std::cell::OnceCell;

use nsh_firebase_core::{
    WireCall,
    wire_gen::{
        AuthSecureDelete, AuthSecureDeleteArgs, AuthSecureGet, AuthSecureGetArgs, AuthSecureSet,
        AuthSecureSetArgs,
    },
};
use nsh_secure_storage::{
    CallOptions, ErrorKind, KeychainAccessibility, SecureStorage, SecureStorageError,
    SecureStorageOptions,
};
use serde_json::json;

use crate::bridge::{NativeError, Reply, arguments};

const ACCOUNT: &str = "nsh_firebase";

fn store() -> SecureStorage {
    thread_local! {
        static STORE: OnceCell<SecureStorage> = const { OnceCell::new() };
    }
    STORE.with(|store| *store.get_or_init(|| SecureStorage::new(options())))
}

fn options() -> SecureStorageOptions {
    let mut options = SecureStorageOptions::default();
    let platform = &mut options.platform;
    for apple in [&mut platform.ios.apple, &mut platform.macos.apple] {
        apple.account_name = ACCOUNT.to_owned();
        apple.accessibility = KeychainAccessibility::FirstUnlockThisDevice;
    }
    platform.android.storage_namespace = Some(ACCOUNT.to_owned());
    platform.windows.account_name = ACCOUNT.to_owned();
    platform.linux.account_name = ACCOUNT.to_owned();
    options
}

pub(crate) async fn answer(name: String, json: String) -> Reply {
    answer_from(store(), &name, &json).await
}

fn call_options(access_group: Option<String>) -> Result<CallOptions, NativeError> {
    let mut call = CallOptions::default();
    if let Some(group) = access_group {
        if !cfg!(any(target_os = "ios", target_os = "macos")) {
            return Err(NativeError::new(
                "core/unavailable",
                "access groups belong to the Apple keychain",
            ));
        }
        let mut platform = options().platform;
        platform.ios.apple.group_id = Some(group.clone());
        platform.macos.apple.group_id = Some(group);
        call.platform = Some(platform);
    }
    Ok(call)
}

async fn answer_from(store: SecureStorage, name: &str, json: &str) -> Reply {
    match name {
        AuthSecureGet::NAME => {
            let args: AuthSecureGetArgs = arguments(name, json)?;
            let options = call_options(args.access_group)?;
            let value = store.read(&args.key, &options).await.map_err(failure)?;
            let value = value.as_ref().map(|value| value.as_str());
            Ok(json!({ "value": value }).to_string())
        }
        AuthSecureSet::NAME => {
            let args: AuthSecureSetArgs = arguments(name, json)?;
            let options = call_options(args.access_group)?;
            let stored = store.write(&args.key, Some(&args.value), &options).await;
            stored.map_err(failure)?;
            Ok("{}".to_owned())
        }
        AuthSecureDelete::NAME => {
            let args: AuthSecureDeleteArgs = arguments(name, json)?;
            let options = call_options(args.access_group)?;
            store.delete(&args.key, &options).await.map_err(failure)?;
            Ok("{}".to_owned())
        }
        _ => Err(NativeError::unavailable()),
    }
}

fn failure(error: SecureStorageError) -> NativeError {
    let code = match error.kind() {
        ErrorKind::NotAvailable
        | ErrorKind::InsecureContext
        | ErrorKind::Locked
        | ErrorKind::MissingEntitlement => "core/unavailable",
        ErrorKind::InvalidKey => "core/invalid-argument",
        ErrorKind::AuthCancelled => "core/cancelled",
        _ => "core/host-error",
    };
    let mut failure = NativeError::new(code, error.message());
    failure.details = Some(json!({ "nativeCode": error.code() }));
    failure
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_value_is_stored_read_and_deleted() {
        let store = SecureStorage::memory();
        let set = r#"{"key":"session","value":"fake"}"#;
        let key = r#"{"key":"session"}"#;
        let call = async |name: &str, json: &str| answer_from(store, name, json).await;
        assert_eq!(
            call(AuthSecureGet::NAME, key).await,
            Ok(r#"{"value":null}"#.into())
        );
        assert_eq!(call(AuthSecureSet::NAME, set).await, Ok("{}".into()));
        assert_eq!(
            call(AuthSecureGet::NAME, key).await,
            Ok(r#"{"value":"fake"}"#.into())
        );
        assert_eq!(call(AuthSecureDelete::NAME, key).await, Ok("{}".into()));
        assert_eq!(
            call(AuthSecureGet::NAME, key).await,
            Ok(r#"{"value":null}"#.into())
        );
    }

    #[tokio::test]
    async fn a_key_that_is_missing_or_empty_is_an_invalid_argument() {
        for json in ["{}", r#"{"key":""}"#] {
            let error = answer_from(SecureStorage::memory(), AuthSecureGet::NAME, json)
                .await
                .unwrap_err();
            assert_eq!(error.code, "core/invalid-argument", "{json}");
        }
    }

    #[test]
    fn an_access_group_reaches_only_the_apple_keychain() {
        let grouped = call_options(Some("TEAM.shared".to_owned()));
        if cfg!(any(target_os = "ios", target_os = "macos")) {
            let platform = grouped.unwrap().platform.unwrap();
            assert_eq!(platform.ios.apple.group_id.as_deref(), Some("TEAM.shared"));
            assert_eq!(platform.ios.apple.account_name, ACCOUNT);
        } else {
            assert_eq!(grouped.unwrap_err().code, "core/unavailable");
        }
        assert!(call_options(None).unwrap().platform.is_none());
    }

    #[test]
    fn a_machine_without_a_keyring_is_unavailable() {
        for kind in [
            ErrorKind::NotAvailable,
            ErrorKind::Locked,
            ErrorKind::MissingEntitlement,
        ] {
            let error = failure(SecureStorageError::new(kind).with_key("session"));
            assert_eq!(error.code, "core/unavailable");
            assert!(!error.message.contains("session"));
        }
    }
}
