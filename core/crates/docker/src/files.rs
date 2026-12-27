//! A container's folders, listed through `exec` — the `archive` endpoint
//! hands a folder over as its whole tree. A plain `sh` script, so busybox and
//! coreutils both answer it; an image without a shell can't be listed, though
//! a file in it can still be read by its path. Swift's `DockerFiles`.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// One line an entry: kind, size (or `-`), name, tab-separated.
pub const SCRIPT: &str = r#"cd -- "$1" 2>/dev/null || { echo "No such folder: $1" >&2; exit 2; }
for f in .* *; do
  case "$f" in .|..) continue;; esac
  [ -e "$f" ] || [ -L "$f" ] || continue
  if [ -L "$f" ]; then t=l; elif [ -d "$f" ]; then t=d; elif [ -f "$f" ]; then t=f; else t=o; fi
  s=-
  [ "$t" = f ] && s=$(stat -c %s -- "$f" 2>/dev/null || echo -)
  printf '%s\t%s\t%s\n' "$t" "$s" "$f"
done"#;

/// What `exec` runs to list `folder`: the script, its `$0`, the folder.
pub fn command(folder: &str) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        SCRIPT.to_owned(),
        "overterm-ls".to_owned(),
        folder.to_owned(),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    File,
    Link,
    Other,
}

impl Kind {
    pub fn letter(self) -> &'static str {
        match self {
            Kind::Folder => "d",
            Kind::File => "f",
            Kind::Link => "l",
            Kind::Other => "o",
        }
    }

    fn of(letter: &str) -> Option<Kind> {
        Some(match letter {
            "d" => Kind::Folder,
            "f" => Kind::File,
            "l" => Kind::Link,
            "o" => Kind::Other,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// Bytes, for a file whose size could be read.
    pub size: Option<i64>,
}

/// Swift's `Int(text)`.
fn int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `a` against `b` as Finder sorts names (Foundation's
/// `localizedStandardCompare`): without regard to case, runs of digits by
/// their value.
pub fn finder_order(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut run = String::new();
                    while let Some(digit) = chars.peek().copied().filter(char::is_ascii_digit) {
                        run.push(digit);
                        chars.next();
                    }
                    run
                };
                let (x, y) = (take(&mut left), take(&mut right));
                let (xs, ys) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let by_value = xs.len().cmp(&ys.len()).then_with(|| xs.cmp(ys));
                if by_value != Ordering::Equal {
                    return by_value;
                }
            }
            (Some(x), Some(y)) => {
                let (x, y) =
                    (x.to_lowercase().collect::<String>(), y.to_lowercase().collect::<String>());
                if x != y {
                    return x.cmp(&y);
                }
                left.next();
                right.next();
            }
        }
    }
}

/// The script's lines → entries, folders first, then by name as Finder
/// sorts them.
pub fn parse(output: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (kind, size, name) = (parts.next()?, parts.next()?, parts.next()?);
            let kind = Kind::of(kind)?;
            (!name.is_empty()).then(|| Entry { name: name.to_owned(), kind, size: int(size) })
        })
        .collect();
    entries.sort_by(|a, b| {
        (b.kind == Kind::Folder)
            .cmp(&(a.kind == Kind::Folder))
            .then_with(|| finder_order(&a.name, &b.name))
    });
    entries
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.ends_with('/') { format!("{folder}{name}") } else { format!("{folder}/{name}") }
}

/// A path's own folder: computed once, never walked.
pub fn parent(path: &str) -> String {
    let mut characters = path.char_indices();
    if path.chars().count() <= 1 {
        return "/".to_owned();
    }
    let last = characters.next_back().map_or(0, |(at, _)| at);
    match path[..last].rfind('/') {
        None | Some(0) => "/".to_owned(),
        Some(slash) => path[..slash].to_owned(),
    }
}

/// `/etc/nginx` → `/`, `/etc`, `/etc/nginx`: the path bar's parts.
pub fn crumbs(path: &str) -> Vec<(String, String)> {
    let mut out = vec![("/".to_owned(), "/".to_owned())];
    let mut walked = String::new();
    for part in path.split('/').filter(|it| !it.is_empty()) {
        walked.push('/');
        walked.push_str(part);
        out.push((part.to_owned(), walked.clone()));
    }
    out
}

/// Where a container's file is kept while the editor has it: under
/// Overterm's own folder, by container and path — `.` and `..` left out, so
/// a path typed as `/../../x` stays inside that folder. A volume's go under
/// `Volumes`.
pub fn local_copy(path: &str, container: &str, root: &Path, folder: &str) -> PathBuf {
    let safe = container.replace('/', "_");
    let parts: Vec<&str> =
        path.split('/').filter(|it| !it.is_empty() && *it != "." && *it != "..").collect();
    let mut copy = root.join(folder).join(if safe == ".." { "_" } else { &safe });
    if parts.is_empty() {
        copy.push("untitled");
    } else {
        for part in parts {
            copy.push(part);
        }
    }
    copy
}
