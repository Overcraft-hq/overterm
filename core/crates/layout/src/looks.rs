//! How the person last looked at each page: its columns, their order, the width of its
//! detail. What a page has there is its own to name and to read. A value that it can't
//! read, for another version wrote it or somebody changed the file, is as one that was
//! never there.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// By the page's name and then by the value's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks(BTreeMap<String, Map<String, Value>>);

impl Looks {
    /// Of a file's text: what isn't a page's values in it is left out.
    pub fn read(text: &[u8]) -> Self {
        let Ok(Value::Object(pages)) = serde_json::from_slice(text) else { return Self::default() };
        let page = |(name, page)| match page {
            Value::Object(values) => Some((name, values)),
            _ => None,
        };
        Self(pages.into_iter().filter_map(page).collect())
    }

    /// The same as a file's text.
    pub fn written(&self) -> String {
        serde_json::to_string_pretty(&self.0).unwrap_or_default() + "\n"
    }

    pub fn get<T: DeserializeOwned>(&self, page: &str, name: &str) -> Option<T> {
        T::deserialize(self.0.get(page)?.get(name)?).ok()
    }

    /// True when that is another than before. One that is as a page looks by itself is
    /// taken out by [`forget`](Self::forget), and follows the page when that changes.
    pub fn keep(&mut self, page: &str, name: &str, value: &impl Serialize) -> bool {
        let Ok(value) = serde_json::to_value(value) else { return false };
        let values = self.0.entry(page.to_owned()).or_default();
        if values.get(name) == Some(&value) {
            return false;
        }
        values.insert(name.to_owned(), value);
        true
    }

    /// True when there was one.
    pub fn forget(&mut self, page: &str, name: &str) -> bool {
        let Some(values) = self.0.get_mut(page) else { return false };
        let was_there = values.remove(name).is_some();
        if values.is_empty() {
            self.0.remove(page);
        }
        was_there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_finds_what_it_kept() {
        let mut looks = Looks::default();
        assert!(looks.keep("activity", "columns", &["cpu", "memory"]));
        assert!(!looks.keep("activity", "columns", &["cpu", "memory"]));
        assert!(looks.keep("activity", "detail", &320.5_f32));
        assert!(looks.keep("kubernetes", "detail", &200_f32));
        let again = Looks::read(looks.written().as_bytes());
        assert_eq!(again, looks);
        assert_eq!(
            again.get::<Vec<String>>("activity", "columns").unwrap(),
            ["cpu".to_owned(), "memory".to_owned()]
        );
        assert_eq!(again.get::<f32>("activity", "detail"), Some(320.5));
        assert_eq!(again.get::<f32>("terraform", "detail"), None);
        assert!(looks.forget("kubernetes", "detail") && !looks.forget("kubernetes", "detail"));
        assert!(!looks.written().contains("kubernetes"));
    }

    #[test]
    fn one_that_cannot_be_read_takes_no_other_with_it() {
        let text = br#"{"activity": {"sort": 7, "detail": 300, "of a newer one": [{}]},
            "terraform": "?", "docker": {"sort": "name"}}"#;
        let looks = Looks::read(text);
        assert_eq!(looks.get::<String>("activity", "sort"), None);
        assert_eq!(looks.get::<f32>("activity", "detail"), Some(300.0));
        assert_eq!(looks.get::<String>("docker", "sort").as_deref(), Some("name"));
        // What a newer version has there stays in the file.
        assert!(looks.written().contains("of a newer one"));
        for text in ["", "[]", "{", "null"] {
            assert_eq!(Looks::read(text.as_bytes()), Looks::default());
        }
    }
}
