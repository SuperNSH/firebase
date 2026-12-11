use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Mutex, PoisonError};

const PUSH_CHARS: &[u8; 64] = b"-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";

const RAND_CHARS: usize = 12;

const MAX_TIMESTAMP_MS: i64 = (1 << 48) - 1;

struct Generator {
    last_ms: i64,
    rand: [u8; RAND_CHARS],
}

static GENERATOR: Mutex<Generator> = Mutex::new(Generator {
    last_ms: 0,
    rand: [0; RAND_CHARS],
});

pub fn push_id(now_ms: i64) -> String {
    let mut maker = GENERATOR.lock().unwrap_or_else(PoisonError::into_inner);
    next_id(&mut maker, now_ms)
}

fn next_id(maker: &mut Generator, now_ms: i64) -> String {
    let now_ms = now_ms.clamp(0, MAX_TIMESTAMP_MS);
    let duplicate = now_ms == maker.last_ms;
    maker.last_ms = now_ms;
    let mut now = now_ms;
    let mut id = ['-'; 8 + RAND_CHARS];
    for slot in id[..8].iter_mut().rev() {
        *slot = push_char((now % 64) as u8);
        now /= 64;
    }
    if duplicate {
        let mut i = RAND_CHARS - 1;
        while i > 0 && maker.rand[i] == 63 {
            maker.rand[i] = 0;
            i -= 1;
        }
        maker.rand[i] = (maker.rand[i] + 1) % 64;
    } else {
        maker.rand = random_72_bits();
    }
    for (slot, index) in id[8..].iter_mut().zip(maker.rand.iter()) {
        *slot = push_char(*index);
    }
    id.iter().collect()
}

fn push_char(index: u8) -> char {
    char::from(PUSH_CHARS[usize::from(index % 64)])
}

fn random_72_bits() -> [u8; RAND_CHARS] {
    let state = RandomState::new();
    let mut rand = [0u8; RAND_CHARS];
    for (i, slot) in rand.iter_mut().enumerate() {
        let mut hasher = state.build_hasher();
        hasher.write_u8(i as u8);
        *slot = (hasher.finish() % 64) as u8;
    }
    rand
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALPHABET: &str = "-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";

    #[test]
    fn an_id_is_twenty_alphabet_characters() {
        let id = push_id(1_767_258_000_123);
        assert_eq!(id.len(), 20, "{id}");
        assert!(id.chars().all(|c| ALPHABET.contains(c)), "{id}");
    }

    #[test]
    fn the_timestamp_is_the_first_eight_characters() {
        let now = 1_767_258_000_123_i64;
        let id = push_id(now);
        let mut decoded = 0_i64;
        for c in id[..8].chars() {
            decoded = decoded * 64 + ALPHABET.find(c).unwrap() as i64;
        }
        assert_eq!(decoded, now);
    }

    #[test]
    fn ids_within_one_millisecond_keep_increasing() {
        let now = 1_767_258_000_500_i64;
        let mut maker = Generator {
            last_ms: 0,
            rand: [0; RAND_CHARS],
        };
        let first = next_id(&mut maker, now);
        let second = next_id(&mut maker, now);
        let third = next_id(&mut maker, now);
        assert!(first < second, "{first} !< {second}");
        assert!(second < third, "{second} !< {third}");
    }

    #[test]
    fn a_later_millisecond_sorts_after_the_last_id() {
        let now = 1_767_258_000_900_i64;
        let last = push_id(now);
        let next_ms = push_id(now + 1);
        assert!(last < next_ms, "{last} !< {next_ms}");
    }

    #[test]
    fn a_time_out_of_range_still_gives_an_id_and_the_next_push_works() {
        for now in [-1, i64::MIN, i64::MAX] {
            assert_eq!(push_id(now).len(), 20, "{now}");
        }
        assert!(push_id(-1).starts_with("--------"));
        assert!(push_id(i64::MAX).starts_with("zzzzzzzz"));
        assert_eq!(push_id(1_767_258_001_000).len(), 20);
    }
}
