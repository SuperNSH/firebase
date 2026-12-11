use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_SESSION_TIMEOUT_MS: u64 = 1_800_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedSession {
    pub id: i64,
    pub last_event_ms: u64,
}

pub(crate) struct Session {
    current: Option<SavedSession>,
    engaged_ms: u64,
    engaged_since_ms: Option<u64>,
    pub timeout_ms: u64,
}

impl Session {
    pub fn new(now_ms: u64) -> Self {
        Self {
            current: None,
            engaged_ms: 0,
            engaged_since_ms: Some(now_ms),
            timeout_ms: DEFAULT_SESSION_TIMEOUT_MS,
        }
    }

    pub fn restore(&mut self, saved: Option<SavedSession>) {
        self.current = saved;
    }

    pub fn saved(&self) -> Option<SavedSession> {
        self.current
    }

    pub fn id(&self, now_ms: u64) -> Option<i64> {
        self.live(now_ms).map(|session| session.id)
    }

    pub fn touch(&mut self, now_ms: u64) -> (i64, u64) {
        let id = match self.id(now_ms) {
            Some(id) => id,
            None => {
                self.engaged_ms = 0;
                self.engaged_since_ms = self.engaged_since_ms.map(|_| now_ms);
                i64::try_from(now_ms / 1000).unwrap_or(i64::MAX).max(1)
            }
        };
        self.current = Some(SavedSession {
            id,
            last_event_ms: now_ms,
        });
        let since = self.engaged_since_ms.unwrap_or(now_ms);
        let engaged = self.engaged_ms + now_ms.saturating_sub(since);
        self.engaged_ms = 0;
        self.engaged_since_ms = self.engaged_since_ms.map(|_| now_ms);
        (id, engaged.max(1))
    }

    pub fn foreground(&mut self, now_ms: u64) {
        self.engaged_since_ms.get_or_insert(now_ms);
    }

    pub fn background(&mut self, now_ms: u64) {
        if let Some(since) = self.engaged_since_ms.take() {
            self.engaged_ms += now_ms.saturating_sub(since);
        }
    }

    fn live(&self, now_ms: u64) -> Option<SavedSession> {
        self.current
            .filter(|session| now_ms.saturating_sub(session.last_event_ms) < self.timeout_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_lasts_until_the_app_is_quiet_for_the_timeout() {
        let mut session = Session::new(10_000);
        assert_eq!(session.id(10_000), None);
        let (first, _) = session.touch(10_000);
        let (same, _) = session.touch(10_000 + DEFAULT_SESSION_TIMEOUT_MS - 1);
        assert_eq!(first, same);
        let later = 10_000 + 3 * DEFAULT_SESSION_TIMEOUT_MS;
        assert_eq!(session.id(later), None);
        let (next, engaged) = session.touch(later);
        assert_ne!(next, first);
        assert_eq!(engaged, 1);
    }

    #[test]
    fn time_in_the_background_is_not_engagement() {
        let mut session = Session::new(1_000);
        session.touch(1_000);
        session.background(1_500);
        session.foreground(9_000);
        assert_eq!(session.touch(9_200).1, 700);
    }

    #[test]
    fn a_restored_session_goes_on() {
        let mut session = Session::new(0);
        session.restore(Some(SavedSession {
            id: 77,
            last_event_ms: 5_000,
        }));
        assert_eq!(session.touch(6_000).0, 77);
    }
}
