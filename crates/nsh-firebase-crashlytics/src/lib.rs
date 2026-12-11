pub mod crashlytics;
pub mod panic;
pub mod types;

pub use nsh_firebase_core::SDK_VERSION;

pub use crate::{
    crashlytics::{Crashlytics, get_crashlytics, is_supported},
    panic::{crash_boundary, install_panic_hook},
    types::{ErrorFrame, NEEDS_NATIVE_TIER, RecordError, UNAVAILABLE, wire},
};
