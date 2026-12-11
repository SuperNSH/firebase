pub const NO_FETCH_YET: &str = "no_fetch_yet";
pub const FETCH_SUCCESS: &str = "success";
pub const FETCH_FAILURE: &str = "failure";
pub const FETCH_THROTTLED: &str = "throttled";

const TRUE_VALUES: [&str; 6] = ["1", "true", "t", "yes", "y", "on"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSource {
    Static,
    Default,
    Remote,
}

impl ValueSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Default => "default",
            Self::Remote => "remote",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfigValue {
    value: String,
    source: ValueSource,
}

impl RemoteConfigValue {
    pub(crate) fn new(value: impl Into<String>, source: ValueSource) -> Self {
        Self {
            value: value.into(),
            source,
        }
    }

    pub(crate) fn unset() -> Self {
        Self::new("", ValueSource::Static)
    }

    pub fn source(&self) -> ValueSource {
        self.source
    }

    pub fn as_string(&self) -> String {
        self.value.clone()
    }

    pub fn as_boolean(&self) -> bool {
        TRUE_VALUES.contains(&self.value.to_lowercase().as_str())
    }

    pub fn as_number(&self) -> f64 {
        let parsed = self.value.trim().parse().unwrap_or(0.0);
        if f64::is_finite(parsed) { parsed } else { 0.0 }
    }

    pub(crate) fn into_option(self) -> Option<String> {
        (self.source != ValueSource::Static).then_some(self.value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfigInfo {
    pub last_fetch_status: String,
    pub fetch_time_ms: Option<u64>,
}
