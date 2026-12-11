pub mod client;
pub mod clock;
pub mod codes;
mod facade;
mod native;
mod realtime;
mod rest;
mod state;
mod sync;
pub mod template;
pub mod transport;
mod validate;
mod value;

pub use crate::{
    client::{FetchAndActivateResult, RemoteConfig, RemoteConfigOptions},
    clock::{Clock, ManualClock, SystemClock},
    codes::{
        FETCH_FAILED, FETCH_TIMEOUT, FORBIDDEN, INVALID_TEMPLATE, MESSAGE_INVALID, NOT_FETCHED,
        STREAM_ERROR, THROTTLED, UNAVAILABLE,
    },
    facade::{RemoteConfigClient, get_remote_config, get_remote_config_with},
    native::{
        NATIVE_FETCH_AND_ACTIVATE, NATIVE_GET, NATIVE_GET_DEFAULTS, NATIVE_SET_DEFAULTS,
        NativeRemoteConfig,
    },
    realtime::{ConfigUpdate, ConfigUpdateObserver},
    state::FetchResponse,
    template::{
        RemoteConfigCondition, RemoteConfigParameter, RemoteConfigTemplate, parse_template,
    },
    transport::Transport,
    validate::{CustomSignals, RemoteConfigSettings},
    value::{
        FETCH_FAILURE, FETCH_SUCCESS, FETCH_THROTTLED, NO_FETCH_YET, RemoteConfigInfo,
        RemoteConfigValue, ValueSource,
    },
};
pub use nsh_firebase_core::SDK_VERSION;
