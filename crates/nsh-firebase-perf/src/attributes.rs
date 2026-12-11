use std::{collections::BTreeMap, sync::Mutex};

use nsh_firebase_core::{FirebaseError, error::INVALID_ARGUMENT, lock};

const MAX_ATTRIBUTES: usize = 5;
const MAX_NAME: usize = 40;
const MAX_VALUE: usize = 100;

#[derive(Default)]
pub(crate) struct Attributes(Mutex<BTreeMap<String, String>>);

impl Attributes {
    pub fn put(&self, name: String, value: String) -> Result<(), FirebaseError> {
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(invalid("an attribute name has 1 to 40 characters"));
        }
        if value.chars().count() > MAX_VALUE {
            return Err(invalid("an attribute value has at most 100 characters"));
        }
        let mut attributes = lock(&self.0);
        if !attributes.contains_key(&name) && attributes.len() >= MAX_ATTRIBUTES {
            return Err(invalid("a trace or metric has at most 5 attributes"));
        }
        attributes.insert(name, value);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<String> {
        lock(&self.0).get(name).cloned()
    }

    pub fn all(&self) -> BTreeMap<String, String> {
        lock(&self.0).clone()
    }

    pub fn remove(&self, name: &str) {
        lock(&self.0).remove(name);
    }
}

pub(crate) fn invalid(message: &str) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_keep_the_sdk_limits() {
        let attributes = Attributes::default();
        assert!(attributes.put("a".repeat(41), String::new()).is_err());
        assert!(attributes.put(String::new(), String::new()).is_err());
        assert!(attributes.put("a".to_owned(), "v".repeat(101)).is_err());
        for n in 0..5 {
            attributes.put(format!("a{n}"), "v".to_owned()).unwrap();
        }
        assert!(attributes.put("sixth".to_owned(), "v".to_owned()).is_err());
        attributes.put("a0".to_owned(), "w".to_owned()).unwrap();
        assert_eq!(attributes.get("a0").as_deref(), Some("w"));
        attributes.remove("a0");
        assert_eq!(attributes.get("a0"), None);
        assert_eq!(attributes.all().len(), 4);
    }
}
