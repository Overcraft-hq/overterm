//! YAML that somebody else wrote, read into the values that JSON has.

use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle, StrInput};
use serde_json::{Map, Number, Value};

/// As deep as `serde_json` goes.
const DEEPEST: usize = 128;
/// A few lines of anchors can stand for more than any memory holds.
const MOST: usize = 500_000;

/// The one document of `text`. `None` where it isn't read whole: it is no YAML, has several
/// documents, goes too deep or is too much. The caller can't tell then what is in it.
pub fn read(text: &str) -> Option<Value> {
    let mut documents = up_to(text, 1)?;
    documents.pop()
}

/// Every document of `text`, or `None` as [`read`] has it.
pub(super) fn all(text: &str) -> Option<Vec<Value>> {
    up_to(text, usize::MAX)
}

fn up_to(text: &str, most: usize) -> Option<Vec<Value>> {
    let parser = Parser::new_from_str(text);
    let mut reader = Reader { parser, anchors: HashMap::new(), left: MOST };
    let mut documents = Vec::new();
    loop {
        match reader.next()? {
            Event::StreamEnd => return Some(documents),
            Event::DocumentStart(_) if documents.len() == most => return None,
            Event::DocumentStart(_) => {
                // A name is of the document that gives it.
                reader.anchors.clear();
                let first = reader.next()?;
                documents.push(reader.value(first, 0)?.0);
            }
            _ => {}
        }
    }
}

struct Reader<'a> {
    parser: Parser<'a, StrInput<'a>>,
    /// What each stands for, and how many values that is.
    anchors: HashMap<usize, (Value, usize)>,
    /// So many values may still come.
    left: usize,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<Event<'a>> {
        self.parser.next_event()?.ok().map(|(event, _)| event)
    }

    fn takes(&mut self, count: usize) -> Option<()> {
        self.left = self.left.checked_sub(count)?;
        Some(())
    }

    /// A value, and how many it is with all that is in it.
    fn value(&mut self, event: Event<'a>, depth: usize) -> Option<(Value, usize)> {
        if depth > DEEPEST {
            return None;
        }
        let before = self.left;
        self.takes(1)?;
        let (value, anchor) = match event {
            Event::Alias(anchor) => {
                let (value, count) = self.anchors.get(&anchor)?.clone();
                self.takes(count)?;
                (value, 0)
            }
            Event::Scalar(text, ScalarStyle::Plain, anchor, None) => (plain(&text), anchor),
            Event::Scalar(text, _, anchor, _) => (text.into_owned().into(), anchor),
            Event::SequenceStart(anchor, _) => {
                let mut list = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        next => list.push(self.value(next, depth + 1)?.0),
                    }
                }
                (list.into(), anchor)
            }
            Event::MappingStart(anchor, _) => (self.mapping(depth)?.into(), anchor),
            _ => return None,
        };
        let count = before - self.left;
        if anchor > 0 {
            // It is held once more.
            self.takes(count)?;
            self.anchors.insert(anchor, (value.clone(), count));
        }
        Some((value, count))
    }

    fn mapping(&mut self, depth: usize) -> Option<Map<String, Value>> {
        let (mut map, mut under) = (Map::new(), Map::new());
        loop {
            let key = match self.next()? {
                Event::MappingEnd => break,
                key => self.value(key, depth + 1)?.0,
            };
            let key = match key {
                Value::String(key) => key,
                Value::Object(_) | Value::Array(_) => return None,
                other => other.to_string(),
            };
            let next = self.next()?;
            let value = self.value(next, depth + 1)?.0;
            // `<<: *others`: what is in there counts where the map itself says nothing.
            match value {
                Value::Object(others) if key == "<<" => under.extend(others),
                Value::Array(lists) if key == "<<" => {
                    let maps = lists.into_iter().rev().filter_map(|it| match it {
                        Value::Object(map) => Some(map),
                        _ => None,
                    });
                    maps.for_each(|it| under.extend(it));
                }
                value => drop(map.insert(key, value)),
            }
        }
        for (key, value) in under {
            map.entry(key).or_insert(value);
        }
        Some(map)
    }
}

/// By YAML 1.2's core schema. A number that JSON has no way to write stays a text.
fn plain(text: &str) -> Value {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return true.into(),
        "false" | "False" | "FALSE" => return false.into(),
        _ => {}
    }
    if let Ok(number) = text.parse::<i64>() {
        // `007` is one to YAML too, and is written as it is only as a text.
        let is_padded = text.trim_start_matches(['-', '+']).starts_with('0') && number != 0;
        return if is_padded { text.into() } else { number.into() };
    }
    let is_number = text.starts_with(|it: char| it.is_ascii_digit() || "+-.".contains(it))
        && text.contains(|it: char| it.is_ascii_digit())
        && text.chars().all(|it| it.is_ascii_digit() || "+-.eE".contains(it));
    let number = text.parse::<f64>().ok().filter(|_| is_number).and_then(Number::from_f64);
    number.map_or_else(|| text.into(), Value::Number)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_helm_renders_is_read() {
        let text = "\
# Source: web/templates/deployment.yaml
kind: Deployment
metadata: {name: web, labels: {version: '1.20', short: 1.20, long: 12345678901234567890}}
spec:
  replicas: 2
  on: yes
  empty:
  base: &base {a: 1, b: [x, 007]}
  more:
    <<: *base
    a: 2
  again: *base
  args:
  - |
    first
    second
  - >-
    one
    line
";
        let read = read(text).unwrap();
        assert_eq!(read["metadata"]["labels"]["version"], "1.20");
        assert_eq!(read["metadata"]["labels"]["short"], json!(1.2));
        assert!(read["metadata"]["labels"]["long"].is_number());
        assert_eq!(read["spec"]["on"], "yes");
        assert_eq!(read["spec"]["empty"], Value::Null);
        assert_eq!(read["spec"]["more"], json!({"a": 2, "b": ["x", "007"]}));
        assert_eq!(read["spec"]["again"], json!({"a": 1, "b": ["x", "007"]}));
        assert_eq!(read["spec"]["args"], json!(["first\nsecond\n", "one line"]));
    }

    #[test]
    fn what_is_not_read_whole_is_not_read() {
        assert!(read("a: [1, 2").is_none());
        assert!(read("a: 1\n---\nb: 2\n").is_none());
        assert!(read("{[a]: 1}").is_none());
        assert!(read("").is_none());
        assert!(read("a: *nobody").is_none());
        assert!(read(&"[".repeat(5_000)).is_none());
        let deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert!(read(&deep).is_none());
        // Ten of ten of ten…
        let mut bomb = String::from("a0: &a0 [1,1,1,1,1,1,1,1,1,1]\n");
        for at in 1..12 {
            let of = vec![format!("*a{}", at - 1); 10].join(",");
            bomb += &format!("a{at}: &a{at} [{of}]\n");
        }
        assert!(read(&bomb).is_none());
    }
}
