use crate::bridge::NativeError;

pub(crate) fn register() {}

pub(crate) fn products() -> Vec<String> {
    Vec::new()
}

pub(crate) fn features() -> Vec<String> {
    Vec::new()
}

pub(crate) fn call(_id: u64, _name: &str, _json: &str) -> Result<(), NativeError> {
    Err(NativeError::unavailable())
}
