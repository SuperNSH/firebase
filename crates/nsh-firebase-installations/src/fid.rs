pub const VALID_FID_PATTERN: &str = "^[cdef][A-Za-z0-9_-]{21}$";

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn generate_fid() -> String {
    let mut bytes = [0_u8; 17];
    random_bytes(&mut bytes);
    bytes[0] = 0b0111_0000 + (bytes[0] % 0b0001_0000);
    let fid = base64url(&bytes);
    fid[..22].to_owned()
}

pub fn is_valid_fid(fid: &str) -> bool {
    let bytes = fid.as_bytes();
    bytes.len() == 22
        && matches!(bytes[0], b'c'..=b'f')
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
}

fn random_bytes(out: &mut [u8]) {
    use std::hash::{BuildHasher, Hasher, RandomState};
    for (i, slot) in out.iter_mut().enumerate() {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u8(i as u8);
        hasher.write_u64(nanos());
        *slot = (hasher.finish() >> (i % 8 * 8)) as u8;
    }
}

fn nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or_default()
}

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[n as usize & 63] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generated_fid_is_22_base64url_characters_with_the_header() {
        let fid = generate_fid();
        assert_eq!(fid.len(), 22, "{fid}");
        assert!(
            fid.chars().next().is_some_and(|c| matches!(c, 'c'..='f')),
            "{fid} must start with the 0b0111 header's c-f"
        );
        assert!(
            fid.chars()
                .skip(1)
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{fid} must be base64url"
        );
        assert!(is_valid_fid(&fid), "{fid}");
    }

    #[test]
    fn two_generated_fids_differ() {
        assert_ne!(generate_fid(), generate_fid());
    }

    #[test]
    fn the_validation_rejects_wrong_shapes() {
        assert!(!is_valid_fid(""));
        assert!(!is_valid_fid("a0123456789abcdef-_xyz1"));
        assert!(!is_valid_fid("c0123456789abcdef-_xy"));
        assert!(!is_valid_fid("c0123456789abcdef-_xy$"));
    }

    #[test]
    fn base64url_matches_the_reference_vectors() {
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64url(&[0xfb, 0xff, 0xbe]), "-_--");
    }
}
