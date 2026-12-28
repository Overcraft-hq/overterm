//! A list as the checks need it. What no check reads is passed over as the answer is
//! read: an environment, what a container is started with, notes that others keep. Whole
//! objects would hold many times what is looked at, and a password is never even built.

use std::fmt;

use overterm_kube_rows::json::{Key, skip};
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use crate::runs::SCHEDULED;

pub(super) fn read(answer: &[u8]) -> Option<Value> {
    let mut json = serde_json::Deserializer::from_slice(answer);
    let value = Slim::Object.deserialize(&mut json).ok()?;
    json.end().ok()?;
    Some(value)
}

/// What an object is, by the key it stands at.
#[derive(Clone, Copy)]
enum Slim {
    Object,
    /// One whose keys are somebody's own: a label may be called `env`.
    Whole,
    /// Only when a run was due is read of them.
    Annotations,
}

impl Slim {
    fn below(self, key: &str) -> Option<Self> {
        match (self, key) {
            (Self::Whole, _) => Some(Self::Whole),
            (Self::Annotations, _) => (key == SCHEDULED).then_some(Self::Whole),
            (Self::Object, "labels" | "selector" | "hard" | "used") => Some(Self::Whole),
            (Self::Object, "annotations") => Some(Self::Annotations),
            (
                Self::Object,
                "env" | "envFrom" | "args" | "command" | "volumes" | "volumeMounts"
                | "managedFields",
            ) => None,
            (Self::Object, _) => Some(Self::Object),
        }
    }
}

impl<'de> DeserializeSeed<'de> for Slim {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, value: D) -> Result<Value, D::Error> {
        value.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Slim {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error> {
        let mut kept = Map::new();
        while let Some(Key(key)) = object.next_key()? {
            match self.below(&key) {
                Some(of) => {
                    let value = object.next_value_seed(of)?;
                    kept.insert(key.into_owned(), value);
                }
                None => skip(&mut object)?,
            }
        }
        Ok(Value::Object(kept))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let mut kept = Vec::new();
        while let Some(value) = list.next_element_seed(self)? {
            kept.push(value);
        }
        Ok(Value::Array(kept))
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_no_check_reads_is_not_kept() {
        let container = json!({ "name": "app", "command": ["cart", "--key=hunter22"],
            "env": [{ "name": "KEY", "value": "hunter22" }], "image": "acme/cart" });
        let list = json!({ "items": [{
            "metadata": { "labels": { "env": "dev", "command": "x" }, "managedFields": [{}],
                "annotations": { SCHEDULED: "then", "last-applied": "hunter22" } },
            "spec": { "selector": { "env": "dev" }, "containers": [container], "on": true,
                "most": -3, "share": 0.5, "none": null },
        }] });
        let kept = json!({ "items": [{
            "metadata": { "labels": { "env": "dev", "command": "x" },
                "annotations": { SCHEDULED: "then" } },
            "spec": { "selector": { "env": "dev" }, "on": true, "most": -3, "share": 0.5,
                "none": null, "containers": [{ "name": "app", "image": "acme/cart" }] },
        }] });
        assert_eq!(read(list.to_string().as_bytes()), Some(kept));
    }

    #[test]
    fn what_is_no_list_is_nothing() {
        let deep = "[".repeat(100_000);
        for answer in ["", "{", "{} {}", &deep] {
            assert_eq!(read(answer.as_bytes()), None);
        }
    }
}
