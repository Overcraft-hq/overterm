//! The variables a request sees (Swift's `APIVariables`), layered as Bruno
//! layers them (runtime over request over folder over environment over
//! collection) and `{{name}}` put in their place.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::bru::Pair;

/// A layer: names and values.
pub type Layer = BTreeMap<String, String>;

/// Every layer a request's variables come from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables {
    /// collection.bru's `vars:pre-request`.
    pub collection: Layer,
    /// The chosen environment's `vars`, its secrets filled in.
    pub environment: Layer,
    /// Each folder's `vars:pre-request`, outermost first.
    pub folders: Vec<Layer>,
    /// The request's own `vars:pre-request`.
    pub request: Layer,
    /// What scripts set and `vars:post-response` captured, kept for the
    /// collection while the app runs.
    pub runtime: Layer,
    /// `{{process.env.NAME}}`: the collection's `.env` over the app's own.
    pub process_env: Layer,
}

impl Variables {
    /// One map, the higher layers winning.
    pub fn merged(&self) -> Layer {
        let mut all = self.collection.clone();
        all.extend(self.environment.clone());
        for folder in &self.folders {
            all.extend(folder.clone());
        }
        all.extend(self.request.clone());
        all.extend(self.runtime.clone());
        all
    }

    /// `text` with each `{{name}}` it knows replaced: values that hold
    /// variables of their own resolved too, a few levels deep. An unknown
    /// name is left as written, so it shows in what was sent.
    pub fn interpolate(&self, text: &str) -> String {
        if !text.contains("{{") {
            return text.to_owned();
        }
        let values = self.merged();
        let mut result = text.to_owned();
        for _ in 0..5 {
            let next = replace(&result, |name| {
                if let Some(name) = name.strip_prefix("process.env.") {
                    return self.process_env.get(name).cloned();
                }
                if let Some(name) = name.strip_prefix('$') {
                    return dynamic(name);
                }
                values.get(name).cloned()
            });
            if next == result {
                break;
            }
            result = next;
        }
        result
    }

    /// The names `text` uses that no layer defines.
    pub fn unresolved(&self, text: &str) -> Vec<String> {
        let mut missing: Vec<String> = Vec::new();
        replace(&self.interpolate(text), |name| {
            if !name.starts_with('$') && !missing.iter().any(|it| it == name) {
                missing.push(name.to_owned());
            }
            None
        });
        missing
    }

    /// The enabled pairs as a map, later ones winning; `@name` (Bruno's
    /// request-local marker) answers to `name`.
    pub fn map(pairs: &[Pair]) -> Layer {
        pairs
            .iter()
            .filter(|pair| pair.enabled)
            .map(|pair| {
                (pair.key.strip_prefix('@').unwrap_or(&pair.key).to_owned(), pair.value.clone())
            })
            .collect()
    }
}

/// Spaces and tabs, as Foundation's `.whitespaces`.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    })
}

fn replace(text: &str, mut value: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        match value(trim_spaces(&inside[..close])) {
            Some(found) => out.push_str(&found),
            None => out.push_str(&rest[open..open + 2 + close + 2]),
        }
        rest = &inside[close + 2..];
    }
    out + rest
}

/// A random number from the standard library's seeded hasher: nothing here
/// needs more than a fresh value each time.
fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_nanos()));
    hasher.finish()
}

fn pick(words: &[&str]) -> String {
    let at = usize::try_from(random() % words.len() as u64).unwrap_or(0);
    words[at].to_owned()
}

/// Bruno's `{{$…}}`: a fresh value each time it is sent.
pub fn dynamic(name: &str) -> Option<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Some(match name {
        "guid" | "randomUUID" => {
            let bytes = (u128::from(random()) << 64 | u128::from(random())).to_be_bytes();
            let mut uuid = bytes;
            uuid[6] = (uuid[6] & 0x0f) | 0x40;
            uuid[8] = (uuid[8] & 0x3f) | 0x80;
            let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
            format!(
                "{}-{}-{}-{}-{}",
                &hex[0..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..32]
            )
        }
        "timestamp" => now.as_secs().to_string(),
        "isoTimestamp" => jiff::Timestamp::from_second(i64::try_from(now.as_secs()).unwrap_or(0))
            .map(|it| it.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
            .unwrap_or_default(),
        "randomInt" => (random() % 1001).to_string(),
        "randomBoolean" => (random() % 2 == 0).to_string(),
        "randomFirstName" => pick(&["Ada", "Alan", "Grace", "Linus", "Margaret", "Ken"]),
        "randomLastName" => {
            pick(&["Lovelace", "Turing", "Hopper", "Torvalds", "Hamilton", "Thompson"])
        }
        "randomEmail" => format!("user{}@example.com", 1000 + random() % 9000),
        "randomWord" => pick(&["alpha", "bravo", "charlie", "delta", "echo"]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_values_look_as_bruno_makes_them() {
        let guid = dynamic("guid").expect("a guid");
        assert_eq!(guid.len(), 36);
        assert_eq!(&guid[14..15], "4");
        assert!(dynamic("isoTimestamp").expect("a time").ends_with('Z'));
        assert!(dynamic("randomInt").expect("a number").parse::<u32>().expect("a number") <= 1000);
        assert_eq!(dynamic("nope"), None);
    }
}
