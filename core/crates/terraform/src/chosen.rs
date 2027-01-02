//! Which places terraform's own settings (`.terraformrc`, `*.tfrc`) name for providers, and
//! nothing else of them: they may hold tokens. Terraform reads these files by an older form
//! of its language, so they have a reader of their own, and a strict one: what isn't
//! understood here may be a place to terraform, and is said to be none that is known.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::de::IgnoredAny;

/// Deeper than any setting is.
const DEEPEST: usize = 16;

/// Places as they are written: from the folder where terraform runs, if they are no full path.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Chosen {
    /// `filesystem_mirror`: folders that an init takes providers from.
    pub(crate) mirrors: Vec<String>,
    /// `dev_overrides`: folders with a program that is started without any init.
    pub(crate) overrides: Vec<String>,
}

impl Chosen {
    /// `None`: nobody can say what they name. JSON that has such places is one too, for
    /// nobody writes them in it; `terraform login` does write its credentials so.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        if text.trim_start().starts_with('{') {
            let names: BTreeMap<String, IgnoredAny> = serde_json::from_str(text).ok()?;
            let has_any = names.keys().any(|it| it.eq_ignore_ascii_case("provider_installation"));
            return (!has_any).then(Self::default);
        }
        let mut tokens = tokens(text)?.into_iter();
        let mut chosen = Self::default();
        for item in items(&mut tokens, 0)? {
            if item.names[0] != "provider_installation" {
                continue;
            }
            for method in item.block()? {
                match &*method.names[0] {
                    "direct" | "network_mirror" => {}
                    "filesystem_mirror" => {
                        for setting in method.block()? {
                            if setting.names[0].eq_ignore_ascii_case("path") {
                                chosen.mirrors.push(setting.text()?);
                            }
                        }
                    }
                    "dev_overrides" => {
                        for program in method.block()? {
                            // A variable in it is worked out, here and not in a mirror's.
                            let place = program.text().filter(|it| !it.contains('$'))?;
                            chosen.overrides.push(place);
                        }
                    }
                    _ => return None,
                }
            }
        }
        Some(chosen)
    }
}

struct Item<'t> {
    /// Never empty.
    names: Vec<Cow<'t, str>>,
    value: Value<'t>,
}

enum Value<'t> {
    Text(Cow<'t, str>),
    Items(Vec<Item<'t>>),
    Other,
}

impl<'t> Item<'t> {
    fn block(self) -> Option<Vec<Item<'t>>> {
        match self.value {
            Value::Items(items) if self.names.len() == 1 => Some(items),
            _ => None,
        }
    }

    fn text(self) -> Option<String> {
        match self.value {
            Value::Text(text) if self.names.len() == 1 => Some(text.into_owned()),
            _ => None,
        }
    }
}

#[derive(PartialEq, Eq)]
enum Token<'t> {
    Text(Cow<'t, str>),
    /// A name, a number, `true`.
    Word(&'t str),
    /// One of `{}[]=,`.
    Mark(char),
}

type Tokens<'t> = std::vec::IntoIter<Token<'t>>;

/// Up to the brace that closes them; at the top, to the end.
fn items<'t>(tokens: &mut Tokens<'t>, depth: usize) -> Option<Vec<Item<'t>>> {
    let mut items = Vec::new();
    loop {
        let mut names = match tokens.next() {
            None if depth == 0 => return Some(items),
            Some(Token::Mark('}')) if depth > 0 => return Some(items),
            Some(Token::Mark(',')) => continue,
            Some(Token::Text(name)) => vec![name],
            Some(Token::Word(name)) => vec![name.into()],
            _ => return None,
        };
        let value = loop {
            match tokens.next()? {
                Token::Text(name) => names.push(name),
                Token::Word(name) => names.push(name.into()),
                Token::Mark('=') => {
                    let first = tokens.next()?;
                    break value(first, tokens, depth)?;
                }
                first @ Token::Mark('{') => break value(first, tokens, depth)?,
                Token::Mark(_) => return None,
            }
        };
        items.push(Item { names, value });
    }
}

fn value<'t>(first: Token<'t>, tokens: &mut Tokens<'t>, depth: usize) -> Option<Value<'t>> {
    if depth == DEEPEST {
        return None;
    }
    Some(match first {
        Token::Text(text) => Value::Text(text),
        Token::Word(_) => Value::Other,
        Token::Mark('{') => Value::Items(items(tokens, depth + 1)?),
        Token::Mark('[') => loop {
            match tokens.next()? {
                Token::Mark(']') => break Value::Other,
                Token::Mark(',') => {}
                first => _ = value(first, tokens, depth + 1)?,
            }
        },
        Token::Mark(_) => return None,
    })
}

fn tokens(text: &str) -> Option<Vec<Token<'_>>> {
    let is_in_word = |it: char| it.is_alphanumeric() || matches!(it, '_' | '-' | '.' | '+');
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if rest.starts_with('#') || rest.starts_with("//") {
            let line = rest.split('\n').next().unwrap_or(rest);
            // Alone it ends a line to some readers, and what comes after it is in none.
            if line.strip_suffix('\r').unwrap_or(line).contains('\r') {
                return None;
            }
            rest = &rest[line.len()..];
        } else if let Some(inside) = rest.strip_prefix("/*") {
            rest = inside.split_once("*/")?.1;
        } else if let Some(inside) = rest.strip_prefix('"') {
            let (text, after) = quoted(inside)?;
            tokens.push(Token::Text(text));
            rest = after;
        } else if is_in_word(first) {
            let (word, after) =
                rest.split_at(rest.find(|it| !is_in_word(it)).unwrap_or(rest.len()));
            if !is_one(word) {
                return None;
            }
            tokens.push(Token::Word(word));
            rest = after;
        } else {
            match first {
                ' ' | '\t' | '\r' | '\n' => {}
                '{' | '}' | '[' | ']' | '=' | ',' => tokens.push(Token::Mark(first)),
                _ => return None,
            }
            rest = &rest[first.len_utf8()..];
        }
    }
    Some(tokens)
}

/// Whether terraform takes all of it for one name or one number. It ends a number at the
/// first letter, and what follows is a name.
fn is_one(word: &str) -> bool {
    let is_name = word.starts_with(|it: char| it.is_ascii_alphabetic() || it == '_')
        && word.chars().all(|it| it.is_ascii_alphanumeric() || matches!(it, '_' | '-' | '.'));
    let is_digits = |it: &str| !it.is_empty() && it.bytes().all(|it| it.is_ascii_digit());
    let number = word.strip_prefix('-').unwrap_or(word);
    is_name
        || number.split_once('.').map_or(is_digits(number), |(a, b)| is_digits(a) && is_digits(b))
}

/// A text up to its last quote, and what is behind that. One with a template in it may have
/// quotes of its own there.
fn quoted(text: &str) -> Option<(Cow<'_, str>, &str)> {
    let mut plain = String::new();
    let mut rest = text;
    loop {
        let (before, after) = rest.split_at(rest.find(['"', '\\', '\n'])?);
        plain.push_str(before);
        if let Some(after) = after.strip_prefix('"') {
            return (!plain.contains("${")).then_some((plain.into(), after));
        }
        let after = after.strip_prefix('\\')?;
        let one = after.chars().next().filter(|it| matches!(it, '"' | '\\'))?;
        plain.push(one);
        rest = &after[1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(Vec<String>, Vec<String>)> {
        Chosen::read(text).map(|it| (it.mirrors, it.overrides))
    }

    /// Terraform took each of these for a place, and started the program that was there.
    #[test]
    fn places_as_terraform_takes_them() {
        for text in [
            "provider_installation {\n  dev_overrides {\n    \"acme/thing\" = \"bin\"\n  }\n  direct {}\n}\n",
            "provider_installation { dev_overrides { \"acme/thing\" = \"bin\" } direct {} }",
            "disable_checkpoint = true provider_installation { dev_overrides { a = \"bin\" } }",
            "\"provider_installation\" { \"dev_overrides\" { \"acme/thing\" = \"bin\" } }",
            "\u{FEFF}# mine\r\nx = [1, -2.5, \"a\", { b = 2 }] // }\nprovider_installation /* { */ {\r\n dev_overrides { a = \"bin\", } }",
        ] {
            assert_eq!(read(text), Some((vec![], vec!["bin".into()])), "{text}");
        }
        let mirrors = r#"
            credentials "app.terraform.io" { token = "x" }
            provider_installation {
              filesystem_mirror { path = "C:\\mirror" include = ["acme/*"] }
              filesystem_mirror { Path = "$HOME/it" }
              network_mirror { url = "https://acme.test/" }
              direct { exclude = ["acme/*"] }
            }"#;
        let named = vec!["C:\\mirror".to_owned(), "$HOME/it".to_owned()];
        assert_eq!(read(mirrors), Some((named, vec![])));
        let json = r#" {"credentials": {"app.terraform.io": {"token": "x"}}}"#;
        for nothing in [json, "", "\n# only\n", "plugin_cache_dir = \"/cache\"", "a \"b\" {}"] {
            assert_eq!(read(nothing), Some((vec![], vec![])), "{nothing}");
        }
    }

    #[test]
    fn what_may_be_a_place_is_said_to_be_unknown() {
        let deep = format!("a = {}{}", "[".repeat(99_999), "]".repeat(99_999));
        for text in [
            "provider_installation { dev_overrides { \"acme/thing\" = \"$BIN\" } }",
            "provider_installation { dev_overrides { \"acme/thing\" = \"${BIN}\" } }",
            "provider_installation { dev_overrides { \"acme/thing\" = \"\\x62in\" } }",
            "provider_installation { dev_overrides { a = <<E\nbin\nE\n } }",
            "provider_installation { dev_overrides { a = [\"bin\"] } }",
            "provider_installation { filesystem_mirror { path = bin } }",
            "provider_installation { another_mirror { path = \"bin\" } }",
            "provider_installation \"a\" { }",
            "provider_installation = \"a\"",
            "{\"provider_installation\": {\"dev_overrides\": {\"acme/thing\": \"bin\"}}}",
            // Terraform reads two things in each, and starts the program.
            "x = 1provider_installation { dev_overrides { a = \"bin\" } }",
            "x = 1provider_installation ignored { dev_overrides { a = \"bin\" } }",
            "x = -1.5provider_installation ignored { dev_overrides { a = \"bin\" } }",
            "x = true+provider_installation ignored { dev_overrides { a = \"bin\" } }",
            "x = a²provider_installation ignored { dev_overrides { a = \"bin\" } }",
            "x = \"a${\"b\" # \"}\"\nprovider_installation { dev_overrides { a = \"bin\" } }",
            "# a\rprovider_installation { dev_overrides { a = \"bin\" } }",
            "provider_installation {",
            "a = \"b",
            "a = \"b\n\"",
            "}",
            "a",
            "a = }",
            "/* a",
            &deep,
        ] {
            assert_eq!(read(text), None, "{}", &text[..text.len().min(80)]);
        }
    }
}
