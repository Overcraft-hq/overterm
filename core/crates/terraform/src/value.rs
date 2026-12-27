//! What a plan or a state says a thing is, once it may be shown.

use std::fmt;

use crate::said;

/// A value of an attribute, an output or an action's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Null,
    Bool(bool),
    /// As Terraform wrote it, digit by digit.
    Number(String),
    Text(String),
    List(Vec<Value>),
    /// In the order of the names.
    Object(Vec<(String, Value)>),
    /// There is one, and it isn't kept.
    Sensitive,
    /// Known once it is applied.
    Unknown,
}

impl Value {
    /// Of an object, the field of this name.
    pub fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Object(fields) => {
                fields.iter().find(|(field, _)| field == name).map(|(_, value)| value)
            }
            _ => None,
        }
    }

    /// The value on one line, a text in it at most `most` characters.
    pub fn said(&self, most: usize) -> String {
        let mut out = String::new();
        self.say(&mut out, most, 0);
        out
    }

    fn say(&self, out: &mut String, most: usize, depth: usize) {
        /// Of a list or an object: how many, and how far in.
        const FIRST: usize = 8;
        const DEEPEST: usize = 3;
        let (open, close, len) = match self {
            Self::Null => return out.push_str("null"),
            Self::Bool(is_so) => return out.push_str(if *is_so { "true" } else { "false" }),
            Self::Number(number) => return out.push_str(number),
            Self::Text(text) => {
                out.push('"');
                out.push_str(&said::cut(&said::escaped(text), most));
                return out.push('"');
            }
            Self::Sensitive => return out.push_str("(sensitive)"),
            Self::Unknown => return out.push_str("(known after apply)"),
            Self::List(items) => ('[', ']', items.len()),
            Self::Object(fields) => ('{', '}', fields.len()),
        };
        out.push(open);
        if depth < DEEPEST {
            for at in 0..len.min(FIRST) {
                if at > 0 {
                    out.push_str(", ");
                }
                match self {
                    Self::List(items) => items[at].say(out, most, depth + 1),
                    Self::Object(fields) => {
                        out.push_str(&said::cut(&said::escaped(&fields[at].0), most));
                        out.push_str(" = ");
                        fields[at].1.say(out, most, depth + 1);
                    }
                    _ => {}
                }
            }
            if len > FIRST {
                out.push_str(&format!(", … {} more", len - FIRST));
            }
        } else if len > 0 {
            out.push('…');
        }
        out.push(close);
    }

    /// The value without what stands under a name that `is_secret`, all of it.
    pub(crate) fn without(&self, is_secret: fn(&str) -> bool) -> Self {
        match self {
            Self::Object(fields) => Self::Object(
                fields
                    .iter()
                    .map(|(name, value)| {
                        let shown = match value {
                            Self::Null | Self::Unknown => value.clone(),
                            _ if is_secret(name) => Self::Sensitive,
                            _ => value.without(is_secret),
                        };
                        (name.clone(), shown)
                    })
                    .collect(),
            ),
            Self::List(items) => {
                Self::List(items.iter().map(|item| item.without(is_secret)).collect())
            }
            _ => self.clone(),
        }
    }
}

/// Where in a value something is: the names and places to it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Path(pub Vec<Step>);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    Name(String),
    Place(usize),
}

impl Path {
    /// The attribute it begins at.
    pub fn attribute(&self) -> Option<&str> {
        match self.0.first() {
            Some(Step::Name(name)) => Some(name),
            _ => None,
        }
    }
}

/// `input.tags["a.b"][0]`, a name in quotes where it couldn't be told from two.
impl fmt::Display for Path {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        for (at, step) in self.0.iter().enumerate() {
            match step {
                Step::Place(place) => write!(out, "[{place}]")?,
                Step::Name(name) if name.contains(['.', '[', ']', '"', ' ']) => {
                    write!(out, "[\"{}\"]", said::escaped(name))?;
                }
                Step::Name(name) => {
                    write!(out, "{}{}", if at > 0 { "." } else { "" }, said::escaped(name))?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Value {
        Value::Text(text.into())
    }

    #[test]
    fn a_value_is_said_on_one_line() {
        assert_eq!(text(&"x".repeat(300)).said(200).chars().count(), 203);
        assert_eq!(text("a\nb").said(200), "\"a\\u{000A}b\"");
        let deep =
            Value::List(vec![Value::List(vec![Value::List(vec![Value::List(vec![Value::Null])])])]);
        assert_eq!(deep.said(9), "[[[[…]]]]");
        assert_eq!(Value::List(Vec::new()).said(9), "[]");
        let many = Value::List((0..10).map(|at| Value::Number(at.to_string())).collect());
        assert_eq!(many.said(9), "[0, 1, 2, 3, 4, 5, 6, 7, … 2 more]");
        let object = Value::Object(vec![
            ("a".into(), Value::Bool(true)),
            ("b\u{202E}".into(), Value::Sensitive),
            ("c".into(), Value::Unknown),
        ]);
        assert_eq!(object.said(9), "{a = true, b\\u{202E} = (sensitive), c = (known after apply)}");
        assert_eq!(object.field("a"), Some(&Value::Bool(true)));
        assert_eq!(object.field("d").or(Value::Null.field("a")), None);
    }

    #[test]
    fn a_path_says_which_of_two_it_is() {
        let path = |steps: &[Step]| Path(steps.to_vec()).to_string();
        let name = |name: &str| Step::Name(name.into());
        assert_eq!(path(&[name("tags"), name("a.b")]), "tags[\"a.b\"]");
        assert_eq!(path(&[name("tags"), name("a"), name("b")]), "tags.a.b");
        assert_eq!(path(&[name("disk"), Step::Place(0), name("size")]), "disk[0].size");
    }
}
