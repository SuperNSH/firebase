use nsh_firebase_core::FirebaseError;

use crate::{paths::percent_decoded, wire::INVALID_ARGUMENT};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StringFormat {
    #[default]
    Raw,
    Base64,
    Base64Url,
    DataUrl,
}

impl StringFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Base64 => "base64",
            Self::Base64Url => "base64url",
            Self::DataUrl => "data_url",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StringData {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

fn invalid(format: StringFormat) -> FirebaseError {
    FirebaseError::new(
        INVALID_ARGUMENT,
        format!("the string is not valid {}", format.as_str()),
    )
}

fn sextet(letter: u8, format: StringFormat) -> Option<u32> {
    let value = match (letter, format) {
        (b'A'..=b'Z', _) => letter - b'A',
        (b'a'..=b'z', _) => letter - b'a' + 26,
        (b'0'..=b'9', _) => letter - b'0' + 52,
        (b'-', StringFormat::Base64Url) | (b'+', StringFormat::Base64) => 62,
        (b'_', StringFormat::Base64Url) | (b'/', StringFormat::Base64) => 63,
        _ => return None,
    };
    Some(u32::from(value))
}

fn base64_bytes(text: &str, format: StringFormat) -> Result<Vec<u8>, FirebaseError> {
    let body = text.trim_end_matches('=');
    if body.len() % 4 == 1 {
        return Err(invalid(format));
    }
    let mut bytes = Vec::with_capacity(body.len() * 6 / 8);
    let (mut value, mut bits) = (0u32, 0u32);
    for letter in body.bytes() {
        let sextet = sextet(letter, format).ok_or_else(|| invalid(format))?;
        value = ((value << 6) | sextet) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((value >> bits) as u8);
        }
    }
    Ok(bytes)
}

fn data_url(text: &str) -> Result<StringData, FirebaseError> {
    let failed = || invalid(StringFormat::DataUrl);
    let (header, body) = text
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(failed)?;
    let (content_type, bytes) = match header.strip_suffix(";base64") {
        Some(content_type) => (content_type, base64_bytes(body, StringFormat::Base64)?),
        None => {
            let bytes = percent_decoded(body).ok_or_else(failed)?;
            std::str::from_utf8(&bytes).map_err(|_| failed())?;
            (header, bytes)
        }
    };
    Ok(StringData {
        bytes,
        content_type: (!content_type.is_empty()).then(|| content_type.to_owned()),
    })
}

pub(crate) fn string_data(text: &str, format: StringFormat) -> Result<StringData, FirebaseError> {
    let bytes = match format {
        StringFormat::Raw => text.as_bytes().to_vec(),
        StringFormat::Base64 | StringFormat::Base64Url => base64_bytes(text, format)?,
        StringFormat::DataUrl => return data_url(text),
    };
    Ok(StringData {
        bytes,
        content_type: None,
    })
}
