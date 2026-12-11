const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

pub(crate) fn refresh_delay(remaining_ms: u64) -> u64 {
    let half = remaining_ms / 2;
    let early = if remaining_ms <= 10 * MINUTE {
        half
    } else {
        (half + 5 * MINUTE).min(remaining_ms - 5 * MINUTE)
    };
    early.clamp(30 * SECOND, DAY)
}

pub(crate) fn retry_delay(failures: u32) -> u64 {
    doubled(30 * SECOND, failures).min(16 * MINUTE)
}

pub(crate) fn throttle_delay(status: u16, failures: u32) -> u64 {
    if matches!(status, 403 | 404) {
        return DAY;
    }
    doubled(SECOND, failures).min(4 * HOUR)
}

fn doubled(first: u64, failures: u32) -> u64 {
    first.saturating_mul(2_u64.saturating_pow(failures.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as JsonValue;

    const VECTORS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contract/engine-vectors/app-check/schedule.json"
    ));

    fn vectors(kind: &str) -> Vec<JsonValue> {
        let all: JsonValue = serde_json::from_str(VECTORS).unwrap();
        all[kind].as_array().unwrap().clone()
    }

    fn number(value: &JsonValue) -> u64 {
        value.as_u64().unwrap()
    }

    #[test]
    fn a_token_refreshes_before_it_expires() {
        for case in vectors("refresh") {
            let delay = refresh_delay(number(&case["ttlMs"]));
            assert_eq!(delay, number(&case["delayMs"]), "{case}");
        }
    }

    #[test]
    fn a_failed_refresh_waits_longer_each_time() {
        for (index, wait) in vectors("retryMs").iter().enumerate() {
            assert_eq!(retry_delay(index as u32 + 1), number(wait));
        }
        assert_eq!(retry_delay(u32::MAX), 16 * MINUTE);
    }

    #[test]
    fn a_refused_recaptcha_exchange_is_held_back() {
        for case in vectors("throttle") {
            let status = number(&case["status"]) as u16;
            for (index, wait) in case["waitsMs"].as_array().unwrap().iter().enumerate() {
                assert_eq!(
                    throttle_delay(status, index as u32 + 1),
                    number(wait),
                    "{case}"
                );
            }
        }
    }
}
