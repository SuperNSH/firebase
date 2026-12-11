mod analytics;
pub mod client;
pub mod clock;
pub mod events;
pub mod model;
mod native;
pub mod observer;
pub mod queue;
mod session;
pub mod storage;
pub mod transport;
pub mod validate;

pub use nsh_firebase_core::SDK_VERSION;

pub use crate::{
    analytics::{FirebaseAnalytics, get_analytics, initialize_analytics, is_supported},
    client::Analytics,
    clock::{Clock, ManualClock, SystemClock},
    events::*,
    model::{AnalyticsConfig, AnalyticsEvent, Batch, Consent, ConsentStatus},
    native::NativeAnalytics,
    observer::FirebaseAnalyticsObserver,
    storage::{EngineStorage, KeyValueStorage, MemoryStorage, ensure_client_id},
    transport::{
        CollectorTransport, InMemoryTransport, MeasurementProtocolTransport, Transport,
        collector_request, mp_collect_request, mp_collect_url,
    },
    validate::{validate_event_name, validate_params, validate_user_property},
};
