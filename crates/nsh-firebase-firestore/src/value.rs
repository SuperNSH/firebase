use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use nsh_core::time::unix_ms;
use nsh_firebase_core::FirebaseError;
use serde::{Deserialize, Serialize};

use crate::{
    reference::DocumentReference,
    wire::{invalid_argument, invalid_data},
};

pub type Fields = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Boolean(bool),
    Integer(i64),
    Double(f64),
    Timestamp(Timestamp),
    String(String),
    Bytes(Bytes),
    Reference(DocumentReference),
    GeoPoint(GeoPoint),
    Array(Vec<Value>),
    Map(Fields),
    Vector(VectorValue),
    FieldValue(FieldValue),
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Delete,
    ServerTimestamp,
    ArrayUnion(Vec<Value>),
    ArrayRemove(Vec<Value>),
    Increment(Box<Value>),
    Minimum(Box<Value>),
    Maximum(Box<Value>),
}

impl FieldValue {
    pub fn array_union<V: Into<Value>>(elements: impl IntoIterator<Item = V>) -> Self {
        Self::ArrayUnion(elements.into_iter().map(Into::into).collect())
    }

    pub fn array_remove<V: Into<Value>>(elements: impl IntoIterator<Item = V>) -> Self {
        Self::ArrayRemove(elements.into_iter().map(Into::into).collect())
    }

    pub fn increment(operand: impl Into<Value>) -> Self {
        Self::Increment(Box::new(operand.into()))
    }

    pub fn minimum(operand: impl Into<Value>) -> Self {
        Self::Minimum(Box::new(operand.into()))
    }

    pub fn maximum(operand: impl Into<Value>) -> Self {
        Self::Maximum(Box::new(operand.into()))
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Delete => "deleteField",
            Self::ServerTimestamp => "serverTimestamp",
            Self::ArrayUnion(_) => "arrayUnion",
            Self::ArrayRemove(_) => "arrayRemove",
            Self::Increment(_) => "increment",
            Self::Minimum(_) => "minimum",
            Self::Maximum(_) => "maximum",
        }
    }
}

macro_rules! value_from {
    ($($from:ty => |$value:ident| $into:expr),* $(,)?) => {
        $(impl From<$from> for Value {
            fn from($value: $from) -> Self {
                $into
            }
        })*
    };
}

value_from! {
    bool => |value| Self::Boolean(value),
    i32 => |value| Self::Integer(value.into()),
    u32 => |value| Self::Integer(value.into()),
    i64 => |value| Self::Integer(value),
    f64 => |value| Self::Double(value),
    &str => |value| Self::String(value.to_owned()),
    String => |value| Self::String(value),
    Timestamp => |value| Self::Timestamp(value),
    GeoPoint => |value| Self::GeoPoint(value),
    Bytes => |value| Self::Bytes(value),
    VectorValue => |value| Self::Vector(value),
    DocumentReference => |value| Self::Reference(value),
    FieldValue => |value| Self::FieldValue(value),
    Fields => |value| Self::Map(value),
}

impl<V: Into<Value>> From<Vec<V>> for Value {
    fn from(values: Vec<V>) -> Self {
        Self::Array(values.into_iter().map(Into::into).collect())
    }
}

impl<V: Into<Value>> From<Option<V>> for Value {
    fn from(value: Option<V>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

#[macro_export]
macro_rules! fields {
    ($($key:expr => $value:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut fields = $crate::Fields::new();
        $(fields.insert(::std::string::String::from($key), $crate::Value::from($value));)*
        fields
    }};
}

const MIN_SECONDS: i64 = -62_135_596_800;
const MAX_SECONDS: i64 = 253_402_300_799;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "TimestampJson", into = "TimestampJson")]
pub struct Timestamp {
    seconds: i64,
    nanoseconds: u32,
}

#[derive(Serialize, Deserialize)]
struct TimestampJson {
    #[serde(rename = "type")]
    kind: String,
    seconds: i64,
    nanoseconds: u32,
}

pub(crate) const TIMESTAMP_TYPE: &str = "firestore/timestamp/1.0";
pub(crate) const GEO_POINT_TYPE: &str = "firestore/geoPoint/1.0";
pub(crate) const BYTES_TYPE: &str = "firestore/bytes/1.0";
pub(crate) const VECTOR_TYPE: &str = "firestore/vectorValue/1.0";
pub(crate) const REFERENCE_TYPE: &str = "firestore/documentReference/1.0";

fn tagged(kind: &str, wanted: &str) -> Result<(), FirebaseError> {
    if kind == wanted {
        return Ok(());
    }
    Err(invalid_argument(format!("the JSON is not a {wanted}")))
}

impl TryFrom<TimestampJson> for Timestamp {
    type Error = FirebaseError;

    fn try_from(json: TimestampJson) -> Result<Self, FirebaseError> {
        tagged(&json.kind, TIMESTAMP_TYPE)?;
        Self::new(json.seconds, json.nanoseconds)
    }
}

impl From<Timestamp> for TimestampJson {
    fn from(value: Timestamp) -> Self {
        Self {
            kind: TIMESTAMP_TYPE.to_owned(),
            seconds: value.seconds,
            nanoseconds: value.nanoseconds,
        }
    }
}

impl Timestamp {
    pub fn new(seconds: i64, nanoseconds: u32) -> Result<Self, FirebaseError> {
        if !(MIN_SECONDS..=MAX_SECONDS).contains(&seconds) {
            return Err(invalid_argument(
                "Timestamp seconds must be a whole number between the years 1 and 9999",
            ));
        }
        if nanoseconds >= 1_000_000_000 {
            return Err(invalid_argument(
                "Timestamp nanoseconds must be a whole number from 0 to 999999999",
            ));
        }
        Ok(Self {
            seconds,
            nanoseconds,
        })
    }

    pub fn now() -> Self {
        Self::from_millis(unix_ms() as i64).unwrap_or(Self {
            seconds: 0,
            nanoseconds: 0,
        })
    }

    pub fn from_millis(milliseconds: i64) -> Result<Self, FirebaseError> {
        Self::new(
            milliseconds.div_euclid(1000),
            (milliseconds.rem_euclid(1000) * 1_000_000) as u32,
        )
    }

    pub fn from_micros(microseconds: i64) -> Result<Self, FirebaseError> {
        Self::new(
            microseconds.div_euclid(1_000_000),
            (microseconds.rem_euclid(1_000_000) * 1000) as u32,
        )
    }

    pub fn seconds(&self) -> i64 {
        self.seconds
    }

    pub fn nanoseconds(&self) -> u32 {
        self.nanoseconds
    }

    pub fn to_millis(&self) -> i64 {
        self.seconds * 1000 + i64::from(self.nanoseconds / 1_000_000)
    }

    pub fn to_micros(&self) -> i64 {
        self.seconds * 1_000_000 + i64::from(self.nanoseconds / 1000)
    }

    pub(crate) fn from_wire(text: &str) -> Result<Self, FirebaseError> {
        parse_rfc3339(text)
            .and_then(|(seconds, nanoseconds)| Self::new(seconds, nanoseconds).ok())
            .ok_or_else(|| invalid_data("the timestampValue is not an RFC 3339 time"))
    }

    pub(crate) fn to_wire(self) -> String {
        let (year, month, day) = civil_from_days(self.seconds.div_euclid(DAY));
        let rest = self.seconds.rem_euclid(DAY);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:06}Z",
            rest / 3600,
            rest / 60 % 60,
            rest % 60,
            self.nanoseconds / 1000
        )
    }
}

fn parse_rfc3339(text: &str) -> Option<(i64, u32)> {
    let digits = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let separators = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if separators
        .iter()
        .any(|(index, byte)| text.as_bytes().get(*index) != Some(byte))
    {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let (hour, minute, second) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut zone = text.get(19..)?;
    let mut nanoseconds = 0;
    if let Some(fraction) = zone.strip_prefix('.') {
        let length = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&length) {
            return None;
        }
        nanoseconds = format!("{:0<9}", &fraction[..length]).parse().ok()?;
        zone = &fraction[length..];
    }
    let offset = match zone {
        "Z" => 0,
        zone => {
            let sign = match zone.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (hours, minutes) = zone.get(1..)?.split_once(':')?;
            sign * (hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60)
        }
    };
    let seconds = days_from_civil(year, month, day) * DAY + hour * 3600 + minute * 60 + second;
    Some((seconds - offset, nanoseconds))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * index + 2) / 5 + 1;
    let month = if index < 10 { index + 3 } else { index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "GeoPointJson", into = "GeoPointJson")]
pub struct GeoPoint {
    latitude: f64,
    longitude: f64,
}

#[derive(Serialize, Deserialize)]
struct GeoPointJson {
    #[serde(rename = "type")]
    kind: String,
    latitude: f64,
    longitude: f64,
}

impl TryFrom<GeoPointJson> for GeoPoint {
    type Error = FirebaseError;

    fn try_from(json: GeoPointJson) -> Result<Self, FirebaseError> {
        tagged(&json.kind, GEO_POINT_TYPE)?;
        Self::new(json.latitude, json.longitude)
    }
}

impl From<GeoPoint> for GeoPointJson {
    fn from(value: GeoPoint) -> Self {
        Self {
            kind: GEO_POINT_TYPE.to_owned(),
            latitude: value.latitude,
            longitude: value.longitude,
        }
    }
}

impl GeoPoint {
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, FirebaseError> {
        if !(-90.0..=90.0).contains(&latitude) {
            return Err(invalid_argument(
                "GeoPoint latitude must be a number from -90 to 90",
            ));
        }
        if !(-180.0..=180.0).contains(&longitude) {
            return Err(invalid_argument(
                "GeoPoint longitude must be a number from -180 to 180",
            ));
        }
        Ok(Self {
            latitude,
            longitude,
        })
    }

    pub fn latitude(&self) -> f64 {
        self.latitude
    }

    pub fn longitude(&self) -> f64 {
        self.longitude
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "BytesJson", into = "BytesJson")]
pub struct Bytes(Vec<u8>);

#[derive(Serialize, Deserialize)]
struct BytesJson {
    #[serde(rename = "type")]
    kind: String,
    bytes: String,
}

impl TryFrom<BytesJson> for Bytes {
    type Error = FirebaseError;

    fn try_from(json: BytesJson) -> Result<Self, FirebaseError> {
        tagged(&json.kind, BYTES_TYPE)?;
        Self::from_base64_string(&json.bytes)
    }
}

impl From<Bytes> for BytesJson {
    fn from(value: Bytes) -> Self {
        Self {
            kind: BYTES_TYPE.to_owned(),
            bytes: value.to_base64(),
        }
    }
}

impl Bytes {
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    pub fn from_base64_string(base64: &str) -> Result<Self, FirebaseError> {
        STANDARD
            .decode(base64)
            .map(Self)
            .map_err(|_| invalid_argument("the text is not base64"))
    }

    pub fn to_base64(&self) -> String {
        STANDARD.encode(&self.0)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(try_from = "VectorJson", into = "VectorJson")]
pub struct VectorValue(Vec<f64>);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorJson {
    #[serde(rename = "type")]
    kind: String,
    vector_values: Vec<f64>,
}

impl TryFrom<VectorJson> for VectorValue {
    type Error = FirebaseError;

    fn try_from(json: VectorJson) -> Result<Self, FirebaseError> {
        tagged(&json.kind, VECTOR_TYPE)?;
        Ok(Self(json.vector_values))
    }
}

impl From<VectorValue> for VectorJson {
    fn from(value: VectorValue) -> Self {
        Self {
            kind: VECTOR_TYPE.to_owned(),
            vector_values: value.0,
        }
    }
}

impl VectorValue {
    pub fn new(values: impl Into<Vec<f64>>) -> Self {
        Self(values.into())
    }

    pub fn as_slice(&self) -> &[f64] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_cross_the_wire_over_the_whole_range() {
        for (text, seconds) in [
            ("0001-01-01T00:00:00.000000Z", MIN_SECONDS),
            ("1969-12-31T23:59:59.000000Z", -1),
            ("2024-02-29T12:30:45.000000Z", 1_709_209_845),
            ("9999-12-31T23:59:59.000000Z", MAX_SECONDS),
        ] {
            let time = Timestamp::from_wire(text).unwrap();
            assert_eq!(time.seconds(), seconds, "{text}");
            assert_eq!(time.to_wire(), text);
        }
    }

    #[test]
    fn a_time_with_an_offset_is_the_same_moment() {
        let time = Timestamp::from_wire("2026-01-01T02:00:00.5+02:00").unwrap();
        assert_eq!(time.to_wire(), "2026-01-01T00:00:00.500000Z");
        assert_eq!(time.to_millis(), 1_767_225_600_500);
        assert_eq!(Timestamp::from_millis(1_767_225_600_500), Ok(time));
        assert_eq!(Timestamp::from_micros(time.to_micros()), Ok(time));
    }

    #[test]
    fn a_text_that_is_no_time_is_refused() {
        for text in [
            "",
            "soon",
            "2026-13-01T00:00:00Z",
            "2026-01-01T00:00:00",
            "2026-01-01T00:00:00.Z",
            "2026-01-01Té0:00:00Z",
        ] {
            assert_eq!(
                Timestamp::from_wire(text).unwrap_err().code,
                crate::wire::INVALID_DATA,
                "{text}"
            );
        }
    }

    #[test]
    fn values_out_of_range_are_refused() {
        assert!(Timestamp::new(MAX_SECONDS + 1, 0).is_err());
        assert!(Timestamp::new(0, 1_000_000_000).is_err());
        assert!(GeoPoint::new(90.1, 0.0).is_err());
        assert!(GeoPoint::new(0.0, f64::NAN).is_err());
        assert!(Bytes::from_base64_string("*").is_err());
    }
}
