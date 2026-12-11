use std::{fmt, str::FromStr};

use nsh_firebase_core::FirebaseError;

use crate::wire::invalid_argument;

const DOCUMENT_ID: &str = "__name__";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldPath {
    segments: Vec<String>,
}

impl FieldPath {
    pub fn new<S: Into<String>>(
        segments: impl IntoIterator<Item = S>,
    ) -> Result<Self, FirebaseError> {
        let segments: Vec<String> = segments.into_iter().map(Into::into).collect();
        if segments.is_empty() || segments.iter().any(String::is_empty) {
            return Err(invalid_argument(
                "a FieldPath needs segments that are not empty",
            ));
        }
        Ok(Self { segments })
    }

    pub fn document_id() -> Self {
        Self::root(DOCUMENT_ID)
    }

    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    pub(crate) fn root(segment: &str) -> Self {
        Self {
            segments: vec![segment.to_owned()],
        }
    }

    pub(crate) fn is_document_id(&self) -> bool {
        self.segments == [DOCUMENT_ID]
    }

    pub(crate) fn child(&self, segment: &str) -> Self {
        let mut segments = self.segments.clone();
        segments.push(segment.to_owned());
        Self { segments }
    }

    pub(crate) fn covers(&self, other: &Self) -> bool {
        other.segments.starts_with(&self.segments)
    }
}

fn is_simple(segment: &str) -> bool {
    segment
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !segment.starts_with(|first: char| first.is_ascii_digit())
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.segments.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            if !is_simple(segment) {
                f.write_str(segment)?;
            } else {
                let escaped = segment.replace('\\', "\\\\").replace('`', "\\`");
                write!(f, "`{escaped}`")?;
            }
        }
        Ok(())
    }
}

impl FromStr for FieldPath {
    type Err = FirebaseError;

    fn from_str(path: &str) -> Result<Self, FirebaseError> {
        if path.is_empty() {
            return Err(invalid_argument("the field path is empty"));
        }
        if path.contains(['~', '*', '/', '[', ']']) {
            return Err(invalid_argument(format!(
                "the field path `{path}` has one of ~ * / [ ]; use a FieldPath"
            )));
        }
        Self::new(path.split('.')).map_err(|_| {
            invalid_argument(format!(
                "the field path `{path}` begins or ends with a dot, or has two together"
            ))
        })
    }
}

pub trait IntoFieldPath {
    fn into_field_path(self) -> Result<FieldPath, FirebaseError>;
}

impl IntoFieldPath for FieldPath {
    fn into_field_path(self) -> Result<FieldPath, FirebaseError> {
        Ok(self)
    }
}

impl IntoFieldPath for &FieldPath {
    fn into_field_path(self) -> Result<FieldPath, FirebaseError> {
        Ok(self.clone())
    }
}

impl IntoFieldPath for &str {
    fn into_field_path(self) -> Result<FieldPath, FirebaseError> {
        self.parse()
    }
}

impl IntoFieldPath for &String {
    fn into_field_path(self) -> Result<FieldPath, FirebaseError> {
        self.parse()
    }
}
