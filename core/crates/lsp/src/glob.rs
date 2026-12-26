//! The protocol's patterns of file names: `*` within a name, `?` one letter,
//! `**` any number of folders and none, `{a,b}` either, `[a-z]` and `[!a-z]`
//! a letter. Paths have `/` between their names, on every system.

use regex::Regex;

#[derive(Debug, Clone)]
pub(crate) struct Glob {
    pattern: String,
    whole: Regex,
}

impl Glob {
    /// Nothing for a pattern that can't be read (a `{` that isn't closed):
    /// it then matches nothing, as a server's slip should.
    pub(crate) fn new(pattern: &str) -> Option<Self> {
        if pattern.is_empty() {
            return None;
        }
        let whole = Regex::new(&expression(pattern)?).ok()?;
        Some(Self { pattern: pattern.to_owned(), whole })
    }

    pub(crate) fn pattern(&self) -> &str {
        &self.pattern
    }

    pub(crate) fn matches(&self, path: &str) -> bool {
        self.whole.is_match(path)
    }
}

/// Whether it begins at the top of the disk: `/a`, `C:/a`.
pub(crate) fn is_full(pattern: &str) -> bool {
    let after_drive = match pattern.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => &pattern[2..],
        _ => pattern,
    };
    after_drive.starts_with('/')
}

/// The folder before the first wildcard of a full pattern
/// (`/a/dir/**/*.go` has `/a/dir`): where a watcher must look.
pub(crate) fn folder(pattern: &str) -> Option<&str> {
    if !is_full(pattern) {
        return None;
    }
    let plain = &pattern[..pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len())];
    let end = plain.rfind('/')?;
    Some(if end == 0 { "/" } else { &plain[..end] })
}

/// `path` below `folder`, without the slash.
pub(crate) fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    let rest = if folder.ends_with('/') { rest } else { rest.strip_prefix('/')? };
    (!rest.is_empty()).then_some(rest)
}

fn expression(pattern: &str) -> Option<String> {
    let letters: Vec<char> = pattern.chars().collect();
    let literal = |letter: char| regex::escape(letter.encode_utf8(&mut [0; 4]));
    let mut out = String::from("^(?s:");
    let (mut open, mut at) = (0_usize, 0);
    while let Some(&letter) = letters.get(at) {
        at += 1;
        match letter {
            '*' if letters.get(at) == Some(&'*') => {
                let begins = at == 1 || letters[at - 2] == '/';
                at += 1;
                match letters.get(at) {
                    Some('/') if begins => {
                        out.push_str("(?:[^/]*/)*");
                        at += 1;
                    }
                    // `dir/**` is the folder too: its slash goes.
                    None if begins && out.ends_with('/') => {
                        out.pop();
                        out.push_str("(?:/.*)?");
                    }
                    _ => out.push_str(".*"),
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '[' => match class(&letters[at..]) {
                Some((class, length)) => {
                    out.push_str(&class);
                    at += length;
                }
                None => out.push_str("\\["),
            },
            '{' => {
                open += 1;
                out.push_str("(?:");
            }
            '}' if open > 0 => {
                open -= 1;
                out.push(')');
            }
            ',' if open > 0 => out.push('|'),
            _ => out.push_str(&literal(letter)),
        }
    }
    (open == 0).then(|| out + ")$")
}

/// What comes after a `[`, up to its `]`, and how long that is.
fn class(letters: &[char]) -> Option<(String, usize)> {
    let is_negated = matches!(letters.first(), Some('!' | '^'));
    let first = usize::from(is_negated);
    // A `]` right at the beginning is one of the letters.
    let end = first + 1 + letters.get(first + 1..)?.iter().position(|&letter| letter == ']')?;
    let mut class = String::from(if is_negated { "[^/" } else { "[" });
    for letter in &letters[first..end] {
        match letter {
            '-' => class.push('-'),
            _ => class.push_str(&regex::escape(letter.encode_utf8(&mut [0; 4]))),
        }
    }
    class.push(']');
    Some((class, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(pattern: &str, yes: &[&str], no: &[&str]) {
        let glob = Glob::new(pattern).unwrap();
        for path in yes {
            assert!(glob.matches(path), "{pattern} is {path}");
        }
        for path in no {
            assert!(!glob.matches(path), "{pattern} isn't {path}");
        }
    }

    #[test]
    fn stars_and_question_marks() {
        check(
            "**/*.go",
            &["/acme/api/main.go", "/main.go", "main.go"],
            &["/acme/api/main.go.orig", "/acme/api/maingo"],
        );
        check("*.go", &["main.go", ".go"], &["/main.go", "cmd/main.go"]);
        check("**/v?.tf", &["/acme/v1.tf", "/acme/vü.tf"], &["/acme/v10.tf", "/acme/v.tf"]);
        check("a?b", &["a-b"], &["a/b"]);
        check("**", &["/anything/at/all", "x", "/a\nb"], &[]);
        check("**/*", &["/acme/.terraform/environment"], &[]);
        check(
            "/acme/envs/**",
            &["/acme/envs", "/acme/envs/prod/main.tf"],
            &["/acme/envs-old/main.tf", "/acme"],
        );
        check(
            "/acme/**/modules.json",
            &["/acme/modules.json", "/acme/envs/prod/.terraform/modules/modules.json"],
            &["/acme/old-modules.json"],
        );
        check("a**b", &["ab", "a/x/b"], &["a/x/c"]);
    }

    #[test]
    fn braces_and_classes() {
        check(
            "**/*.{go,mod,sum,work}",
            &["/acme/a.go", "/acme/go.mod", "/acme/go.sum", "/acme/go.work"],
            &["/acme/go.works", "/acme/a.rs"],
        );
        check(
            "**/{Cargo.{toml,lock},rust-analyzer.toml}",
            &["/acme/Cargo.lock", "/acme/rust-analyzer.toml"],
            &["/acme/Cargo.json"],
        );
        check("**/file[0-9].txt", &["/acme/file7.txt"], &["/acme/fileA.txt"]);
        check("**/file[!0-9].txt", &["/acme/fileA.txt"], &["/acme/file7.txt"]);
        check("a[!x]b", &["a-b"], &["a/b", "axb"]);
        check("a[]x]b", &["a]b", "axb"], &["ab", "a]x]b"]);
        check("[\\&&<a~]", &["\\", "&", "<", "~"], &["b"]);
    }

    #[test]
    fn the_rest_is_as_written() {
        check("**/a+b (copy).$x", &["/acme/a+b (copy).$x"], &["/acme/aab (copy).$x"]);
        check("**/[ab", &["/acme/[ab"], &["/acme/a"]);
        check("a,b}", &["a,b}"], &[]);
        assert!(Glob::new("**/*.{go,mod").is_none() && Glob::new("").is_none());
        assert!(Glob::new("[z-a]").is_none(), "no such class");
        // Nesting without end is refused, and nothing here takes long.
        assert!(Glob::new(&"{".repeat(100_000)).is_none());
        assert!(Glob::new(&format!("{}{}", "{".repeat(10_000), "}".repeat(10_000))).is_none());
        check(&"**/".repeat(200), &[&"a/".repeat(5_000)], &["a"]);
    }

    #[test]
    fn the_folder_before_the_first_wildcard() {
        assert_eq!(folder("/acme/go/**/*.{go,mod}"), Some("/acme/go"));
        assert_eq!(folder("C:/acme/go/*.go"), Some("C:/acme/go"));
        assert_eq!(folder("/acme/Cargo.toml"), Some("/acme"));
        assert_eq!(folder("/*.go"), Some("/"));
        assert_eq!(folder("**/*.go"), None);
        assert_eq!(folder("src/*.go"), None);
    }

    #[test]
    fn below_is_only_below() {
        assert_eq!(below("/acme/repo/a", "/acme/repo"), Some("a"));
        assert_eq!(below("/acme/repo/a", "/"), Some("acme/repo/a"));
        assert_eq!(below("/acme/repo-old/a", "/acme/repo"), None);
        assert_eq!(below("/acme/repo", "/acme/repo"), None);
        assert_eq!(below("/acme/repo/", "/acme/repo"), None);
    }
}
