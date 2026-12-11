pub use nsh_firebase_core::wire_gen::codes::remote_config::{
    FETCH_FAILED, FETCH_TIMEOUT, FORBIDDEN, MESSAGE_INVALID, NOT_FETCHED, STREAM_ERROR, THROTTLED,
};

pub const UNAVAILABLE: &str = "remote-config/unavailable";
pub const INVALID_TEMPLATE: &str = "remote-config/invalid-template";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_stable() {
        assert_eq!(UNAVAILABLE, "remote-config/unavailable");
        assert_eq!(INVALID_TEMPLATE, "remote-config/invalid-template");
    }
}
