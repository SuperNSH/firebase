use nsh_core::storage::Storage;

pub const SHARED_CACHE_BYTES: usize = 3 * 1024 * 1024;

const CACHES: [&str; 3] = [
    "nsh.firebase.firestore.",
    "nsh.firebase.database.",
    "nsh.firebase.data-connect.",
];

pub fn cache_room(key: &str, limit: usize) -> usize {
    let others: usize = Storage::get_all_keys()
        .iter()
        .filter(|known| known.as_str() != key)
        .filter(|known| CACHES.iter().any(|prefix| known.starts_with(prefix)))
        .filter_map(|known| Storage::get_item(known))
        .map(|text| text.len())
        .sum();
    limit.min(SHARED_CACHE_BYTES.saturating_sub(others))
}

pub fn remove_saved_except(prefix: &str, kept: &str) {
    for key in Storage::get_all_keys() {
        if key.starts_with(prefix) && key != kept {
            Storage::remove_item(&key);
        }
    }
}

pub fn remove_saved_without_writes(prefix: &str, kept: &str) {
    for key in Storage::get_all_keys() {
        if !key.starts_with(prefix) || key == kept {
            continue;
        }
        let unsent = Storage::get_item(&key)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|saved| {
                saved["writes"]
                    .as_array()
                    .is_some_and(|list| !list.is_empty())
            });
        if !unsent {
            Storage::remove_item(&key);
        }
    }
}

pub fn newest_that_fit(lengths: &[usize], room: usize) -> usize {
    let mut used = 0;
    for (index, length) in lengths.iter().enumerate().rev() {
        used += length + 1;
        if used > room {
            return index + 1;
        }
    }
    0
}

pub fn token_subject(token: Option<&str>) -> String {
    let subject = || {
        let payload = token?.split('.').nth(1)?;
        let claims: serde_json::Value = serde_json::from_slice(&decode_url(payload)?).ok()?;
        Some(claims["sub"].as_str()?.to_owned())
    };
    subject().unwrap_or_default()
}

fn decode_url(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut held, mut bits) = (0_u32, 0);
    for symbol in text.trim_end_matches('=').bytes() {
        let value = match symbol {
            b'A'..=b'Z' => symbol - b'A',
            b'a'..=b'z' => symbol - b'a' + 26,
            b'0'..=b'9' => symbol - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_items_that_fit_are_kept() {
        assert_eq!(newest_that_fit(&[4, 4, 4], 100), 0);
        assert_eq!(newest_that_fit(&[4, 4, 4], 10), 1);
        assert_eq!(newest_that_fit(&[4, 4, 4], 4), 3);
        assert_eq!(newest_that_fit(&[], 0), 0);
    }

    #[test]
    fn a_token_names_its_user() {
        let token = "x.eyJzdWIiOiJhZGEifQ.y";
        assert_eq!(token_subject(Some(token)), "ada");
        assert_eq!(token_subject(Some("owner")), "");
        assert_eq!(token_subject(None), "");
    }
}
