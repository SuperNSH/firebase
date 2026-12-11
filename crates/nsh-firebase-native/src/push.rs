use nsh_core::prelude::Registry;

#[cfg(all(feature = "messaging", target_os = "android"))]
#[path = "push_android.rs"]
mod android;
#[cfg(all(feature = "messaging", target_os = "ios", nshfb_messaging))]
#[path = "push_ios.rs"]
mod ios;

#[cfg_attr(
    not(all(feature = "messaging", any(target_os = "ios", target_os = "android"))),
    allow(unused_variables)
)]
pub(crate) fn register(registry: &mut Registry) {
    #[cfg(all(feature = "messaging", any(target_os = "ios", target_os = "android")))]
    nsh_extra::parts::push(registry);
    #[cfg(all(feature = "messaging", target_os = "ios", nshfb_messaging))]
    ios::install();
    #[cfg(all(feature = "messaging", target_os = "android"))]
    android::install();
}

#[cfg(any(test, all(feature = "messaging", target_os = "ios", nshfb_messaging)))]
pub(crate) struct Held<T> {
    items: std::sync::Mutex<(u64, Vec<(u64, T)>)>,
}

#[cfg(any(test, all(feature = "messaging", target_os = "ios", nshfb_messaging)))]
impl<T> Held<T> {
    pub(crate) const fn new() -> Self {
        Self {
            items: std::sync::Mutex::new((0, Vec::new())),
        }
    }

    pub(crate) fn hold(&self, item: T) -> u64 {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.0 += 1;
        let token = items.0;
        items.1.push((token, item));
        token
    }

    pub(crate) fn take(&self, token: u64) -> Option<T> {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        let index = items.1.iter().position(|(held, _)| *held == token)?;
        Some(items.1.swap_remove(index).1)
    }
}

#[cfg(any(test, all(feature = "messaging", target_os = "ios", nshfb_messaging)))]
pub(crate) fn shown(bits: u8) -> [bool; 4] {
    [1, 2, 4, 8].map(|bit| bits & bit != 0)
}

#[cfg(any(test, all(feature = "messaging", target_os = "ios", nshfb_messaging)))]
pub(crate) fn is_fcm(payload: &serde_json::Value) -> bool {
    payload.get("gcm.message_id").is_some()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_held_completion_is_taken_once() {
        let held = Held::new();
        let first = held.hold("first");
        let second = held.hold("second");
        assert_ne!(first, second);
        assert_eq!(held.take(first), Some("first"));
        assert_eq!(held.take(first), None);
        assert_eq!(held.take(second + 1), None);
        assert_eq!(held.take(second), Some("second"));
    }

    #[test]
    fn presentation_bits_are_banner_list_sound_badge() {
        assert_eq!(shown(0), [false; 4]);
        assert_eq!(shown(0b1111), [true; 4]);
        assert_eq!(shown(0b0101), [true, false, true, false]);
        assert_eq!(shown(0b1010), [false, true, false, true]);
    }

    #[test]
    fn only_a_message_from_fcm_takes_the_firebase_presentation() {
        assert!(is_fcm(&json!({ "gcm.message_id": "m-1", "aps": {} })));
        assert!(!is_fcm(&json!({ "aps": { "alert": "local" } })));
        assert!(!is_fcm(&Value::Null));
    }
}
