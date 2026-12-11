use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

use crate::{
    model::{AnalyticsConfig, AnalyticsEvent, Batch, Consent, ConsentStatus},
    session::{SavedSession, Session},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    #[serde(default)]
    collection_enabled: Option<bool>,
    #[serde(default)]
    consent: Consent,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    user_properties: Map<String, JsonValue>,
    #[serde(default)]
    default_params: Map<String, JsonValue>,
    #[serde(default)]
    session: Option<SavedSession>,
    #[serde(default)]
    events: Vec<AnalyticsEvent>,
}

pub(crate) enum Action {
    None,
    Send { batch: Batch },
}

pub(crate) struct QueueState {
    pub config: AnalyticsConfig,
    pub client_id: String,
    queue: VecDeque<AnalyticsEvent>,
    in_flight: Option<Batch>,
    attempt: u32,
    pub next_send_at_ms: u64,
    pub consent: Consent,
    pub user_id: Option<String>,
    pub user_properties: JsonValue,
    pub dropped_events: u64,
    pub collection_enabled: Option<bool>,
    pub collects_by_default: bool,
    pub default_params: Map<String, JsonValue>,
    pub session: Session,
    pub debug: bool,
}

impl QueueState {
    pub fn new(config: AnalyticsConfig, next_send_at_ms: u64) -> Self {
        let now_ms = next_send_at_ms.saturating_sub(config.flush_interval_ms);
        Self {
            config,
            client_id: String::new(),
            queue: VecDeque::new(),
            in_flight: None,
            attempt: 0,
            next_send_at_ms,
            consent: Consent::default(),
            user_id: None,
            user_properties: JsonValue::Object(Map::new()),
            dropped_events: 0,
            collection_enabled: None,
            collects_by_default: true,
            default_params: Map::new(),
            session: Session::new(now_ms),
            debug: false,
        }
    }

    pub fn blocked(&self) -> bool {
        self.consent.analytics_storage == ConsentStatus::Denied
            || !self.collection_enabled.unwrap_or(self.collects_by_default)
    }

    pub fn full(&self) -> bool {
        self.queue.len() >= self.config.max_batch_size
    }

    pub fn saved(&self) -> Saved {
        let in_flight = self.in_flight.iter().flat_map(|batch| &batch.events);
        Saved {
            collection_enabled: self.collection_enabled,
            consent: self.consent,
            user_id: self.user_id.clone(),
            user_properties: self
                .user_properties
                .as_object()
                .cloned()
                .unwrap_or_default(),
            default_params: self.default_params.clone(),
            session: self.session.saved(),
            events: in_flight.chain(&self.queue).cloned().collect(),
        }
    }

    pub fn restore(&mut self, saved: Saved, with_events: bool) {
        self.collection_enabled = saved.collection_enabled;
        self.consent = saved.consent;
        self.user_id = saved.user_id;
        self.user_properties = JsonValue::Object(saved.user_properties);
        self.default_params = saved.default_params;
        self.session.restore(saved.session);
        if with_events {
            self.queue = saved.events.into();
        }
        while self.queue.len() > self.config.max_queue_size {
            self.queue.pop_front();
            self.dropped_events += 1;
        }
    }

    pub fn reset(&mut self, client_id: String, now_ms: u64) {
        let timeout_ms = self.session.timeout_ms;
        self.client_id = client_id;
        self.queue.clear();
        self.in_flight = None;
        self.attempt = 0;
        self.user_id = None;
        self.user_properties = JsonValue::Object(Map::new());
        self.default_params = Map::new();
        self.session = Session::new(now_ms);
        self.session.timeout_ms = timeout_ms;
    }

    pub fn pending(&self) -> usize {
        self.queue.len()
            + self
                .in_flight
                .as_ref()
                .map_or(0, |batch| batch.events.len())
    }

    pub fn push(&mut self, mut event: AnalyticsEvent, now_ms: u64) {
        if self.blocked() {
            self.dropped_events += 1;
            return;
        }
        if let Some(params) = event.params.as_object_mut() {
            for (name, value) in &self.default_params {
                params.entry(name).or_insert_with(|| value.clone());
            }
        }
        let (session_id, engagement_ms) = self.session.touch(now_ms);
        event.session_id = Some(session_id);
        event.engagement_ms = Some(engagement_ms);
        event.debug = self.debug;
        if self.queue.len() >= self.config.max_queue_size {
            self.queue.pop_front();
            self.dropped_events += 1;
        }
        self.queue.push_back(event);
        if self.queue.len() >= self.config.max_batch_size {
            self.next_send_at_ms = now_ms;
        }
    }

    pub fn take_action(&mut self, now_ms: u64, force: bool) -> Action {
        if self.blocked() {
            return Action::None;
        }
        if let Some(in_flight) = self.in_flight.clone() {
            if now_ms >= self.next_send_at_ms {
                return Action::Send { batch: in_flight };
            }
            return Action::None;
        }
        if self.queue.is_empty() || !(force || self.full() || now_ms >= self.next_send_at_ms) {
            return Action::None;
        }
        let events: Vec<_> = self
            .queue
            .drain(..self.config.max_batch_size.min(self.queue.len()))
            .collect();
        let batch = Batch {
            client_id: self.client_id.clone(),
            user_id: self.user_id.clone(),
            user_properties: self.user_properties_mp(),
            non_personalized_ads: self.consent.non_personalized_ads(),
            ad_user_data: self.consent.ad_user_data,
            ad_personalization: self.consent.ad_personalization,
            events,
        };
        self.in_flight = Some(batch.clone());
        Action::Send { batch }
    }

    pub fn record_success(&mut self, now_ms: u64) {
        self.in_flight = None;
        self.attempt = 0;
        self.next_send_at_ms = now_ms.saturating_add(self.config.flush_interval_ms);
    }

    pub fn record_failure(&mut self, now_ms: u64) {
        let Some(batch) = &self.in_flight else {
            return;
        };
        self.attempt += 1;
        if self.attempt > self.config.max_retries {
            self.dropped_events += batch.events.len() as u64;
            self.in_flight = None;
            self.attempt = 0;
            self.next_send_at_ms = now_ms.saturating_add(self.config.flush_interval_ms);
            return;
        }
        let shift = self.attempt.saturating_sub(1).min(16);
        let backoff = self
            .config
            .retry_base_ms
            .saturating_mul(1u64 << shift)
            .min(self.config.retry_max_ms);
        self.next_send_at_ms = now_ms.saturating_add(backoff);
    }

    pub fn set_consent(&mut self, consent: Consent) {
        self.consent = Consent {
            analytics_storage: consent.analytics_storage,
            ad_storage: consent.ad_storage.or(self.consent.ad_storage),
            ad_user_data: consent.ad_user_data.or(self.consent.ad_user_data),
            ad_personalization: consent
                .ad_personalization
                .or(self.consent.ad_personalization),
        };
    }

    pub fn set_user_id(&mut self, user_id: Option<&str>) {
        self.user_id = user_id.map(str::to_owned);
    }

    pub fn set_user_property(&mut self, key: &str, value: JsonValue) {
        if let Some(object) = self.user_properties.as_object_mut() {
            if value.is_null() {
                object.remove(key);
            } else {
                object.insert(key.to_owned(), value);
            }
        }
    }

    pub fn user_properties_mp(&self) -> JsonValue {
        let mut shaped = Map::new();
        if let Some(object) = self.user_properties.as_object() {
            for (key, value) in object {
                shaped.insert(key.clone(), serde_json::json!({ "value": value }));
            }
        }
        JsonValue::Object(shaped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> AnalyticsConfig {
        AnalyticsConfig {
            force_pure: false,
            flush_interval_ms: 10_000,
            max_batch_size: 3,
            max_queue_size: 6,
            retry_base_ms: 1_000,
            retry_max_ms: 8_000,
            max_retries: 2,
        }
    }

    fn event(name: &str, now_ms: u64) -> AnalyticsEvent {
        AnalyticsEvent::new(name, json!({}), now_ms)
    }

    #[test]
    fn a_full_batch_is_due_immediately_and_bounded() {
        let mut state = QueueState::new(config(), 10_000);
        state.client_id = "cid".to_owned();
        state.push(event("a", 1), 1);
        state.push(event("b", 2), 2);
        assert!(matches!(state.take_action(1, false), Action::None));
        state.push(event("c", 3), 3);
        let Action::Send { batch } = state.take_action(3, false) else {
            panic!("a full batch must be due");
        };
        assert_eq!(batch.events.len(), 3);
        assert_eq!(batch.events[0].name, "a");
    }

    #[test]
    fn the_queue_bounded_drops_the_oldest_and_counts() {
        let mut state = QueueState::new(config(), 0);
        state.client_id = "cid".to_owned();
        for i in 0..8_u64 {
            state.push(event(&format!("e{i}"), i), i);
        }
        assert_eq!(state.dropped_events, 2);
        assert_eq!(state.pending(), 6);
    }

    #[test]
    fn denied_consent_drops_new_events_and_blocks_sends() {
        let mut state = QueueState::new(config(), 0);
        state.client_id = "cid".to_owned();
        state.push(event("a", 1), 1);
        state.set_consent(Consent {
            analytics_storage: ConsentStatus::Denied,
            ..Consent::default()
        });
        state.push(event("b", 2), 2);
        assert_eq!(state.dropped_events, 1);
        assert!(matches!(state.take_action(9_999, true), Action::None));
    }

    #[test]
    fn consent_optionals_merge_across_calls_like_the_ts_client() {
        let mut state = QueueState::new(config(), 0);
        state.client_id = "cid".to_owned();
        state.set_consent(Consent {
            analytics_storage: ConsentStatus::Granted,
            ad_storage: Some(ConsentStatus::Denied),
            ad_personalization: Some(ConsentStatus::Denied),
            ..Consent::default()
        });
        state.set_consent(Consent::default());
        state.push(event("a", 1), 1);
        state.push(event("b", 2), 2);
        state.push(event("c", 3), 3);
        let Action::Send { batch } = state.take_action(3, false) else {
            panic!("a full batch must be due after re-granting");
        };
        assert!(
            batch.non_personalized_ads,
            "the standing ad-personalization denial must survive an analytics-storage-only update"
        );
    }

    #[test]
    fn a_failure_schedules_backoff_then_the_cap_drops_the_batch() {
        let mut state = QueueState::new(config(), 0);
        state.client_id = "cid".to_owned();
        state.push(event("a", 1), 1);
        state.push(event("b", 2), 2);
        state.push(event("c", 3), 3);
        let Action::Send { .. } = state.take_action(3, false) else {
            panic!("full batch due");
        };
        state.record_failure(3);
        assert!(matches!(state.take_action(1_002, false), Action::None));
        let Action::Send { batch } = state.take_action(1_003, false) else {
            panic!("backoff elapsed at 1003");
        };
        assert_eq!(batch.events.len(), 3);
        state.record_failure(1_003);
        let Action::Send { .. } = state.take_action(3_003, false) else {
            panic!("second backoff elapsed");
        };
        state.record_failure(3_003);
        assert_eq!(state.dropped_events, 3);
        assert_eq!(state.pending(), 0);
        assert!(matches!(state.take_action(3_002, false), Action::None));
    }

    #[test]
    fn user_properties_merge_and_shape_for_mp() {
        let mut state = QueueState::new(config(), 0);
        state.set_user_property("difficulty", json!("hard"));
        state.set_user_property("difficulty", json!("easy"));
        state.set_user_property("level", json!(7));
        assert_eq!(
            state.user_properties_mp(),
            json!({"difficulty": {"value": "easy"}, "level": {"value": 7}})
        );
    }
}
