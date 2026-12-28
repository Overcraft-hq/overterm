//! Files and folders named in plain text: where such a name begins and ends, by Ghostty's
//! rules (its `config/url.zig`), and which one on this computer it is, by the Swift app's
//! (`FileLink`). A name has a separator in it, `src/main.rs`; a bare `main.rs` may be any
//! word. One with a blank in it isn't found.

use std::ops::Range;
use std::path::{Path, PathBuf};

use overterm_platform::is_this_machine;

/// What a name in the text leads to. Line and column count from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// As it was looked for: a link isn't followed.
    pub path: PathBuf,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Where the text of a name is looked up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders {
    /// One that doesn't begin at the root, in this order.
    pub beside: Vec<PathBuf>,
    /// What `~` is.
    pub home: Option<PathBuf>,
}

/// What may be a name at a place in a text without blanks. Whether there is such a file
/// is for [`find`].
pub fn around(text: &[char], at: usize) -> Option<Range<usize>> {
    let mut start = 0;
    while start <= at {
        match name(text, start) {
            Some(end) if at < end => return Some(start..end),
            Some(end) => start = end,
            None => start += 1,
        }
    }
    None
}

/// No path is longer.
const LONGEST: usize = 4096;

fn is_separator(char: char) -> bool {
    char == '/' || cfg!(windows) && char == '\\'
}

fn is_word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

fn is_in_a_path(char: char) -> bool {
    is_word(char) || is_separator(char) || "-.~:?#@!$&*+;=%".contains(char)
}

/// Where the name that begins at `start` ends.
fn name(text: &[char], start: usize) -> Option<usize> {
    let before = start.checked_sub(1).map(|it| text[it]);
    let after_word = before.is_some_and(is_word);
    let rest = &text[start..text.len().min(start + LONGEST)];
    let is = |at: usize, wanted: fn(char) -> bool| rest.get(at).is_some_and(|it| wanted(*it));
    let words = |from: usize| {
        let part = |it: &&char| is_word(**it) || matches!(**it, '-' | '.');
        from + rest.iter().skip(from).take_while(part).count()
    };
    let prefix = match *rest.first()? {
        // A program's own word for a file, as compilers and `ls --hyperlink` print it.
        'f' if !after_word && rest.starts_with(&['f', 'i', 'l', 'e', ':', '/', '/']) => 7,
        first if is_separator(first) => {
            let is_inside = before.is_some_and(|it| is_word(it) || it == '~' || is_separator(it));
            // Two of them begin another computer's, or the rest of an address.
            if is_inside || is(1, is_separator) {
                return None;
            }
            1
        }
        '~' if !after_word && is(1, is_separator) => 2,
        '.' if !after_word && before != Some('.') => {
            let end = words(0);
            // `./`, `../` and `.github/`.
            if !is(end, is_separator) || end > 2 && is(1, |it| it == '.') {
                return None;
            }
            end + 1
        }
        first if cfg!(windows) && first.is_ascii_alphabetic() && is(1, |it| it == ':') => {
            if after_word || !is(2, is_separator) {
                return None;
            }
            3
        }
        first
            if is_word(first)
                && !after_word
                && !matches!(before, Some('.' | '-' | '$' | '/' | '\\')) =>
        {
            let end = words(0);
            // `and/or` is none: there is a dot somewhere in one that begins so.
            let part = |it: &&char| is_in_a_path(**it);
            if !is(end, is_separator) || !rest.iter().take_while(part).any(|it| *it == '.') {
                return None;
            }
            end + 1
        }
        _ => return None,
    };
    let mut end = prefix + rest[prefix..].iter().take_while(|it| is_in_a_path(**it)).count();
    // `a.ts(3,5)`: a place, as some compilers write it.
    if rest.get(end) == Some(&'(') {
        let inside = rest[end + 1..].iter().take_while(|it| it.is_ascii_digit() || **it == ',');
        let close = end + 1 + inside.count();
        if close > end + 1 && rest.get(close) == Some(&')') {
            end = close + 1;
        }
    }
    // A sentence's own, or what stands before a compiler's words.
    while end > prefix && matches!(rest[end - 1], '.' | ':' | ';' | '!' | '?') {
        end -= 1;
    }
    (end > prefix).then_some(start + end)
}

/// The file or folder that a name says, and how much of its letters are the name and the
/// place in it: `src/a.rs:12:use` is one of `git grep`'s. Reads the disk.
pub fn find(name: &str, folders: &Folders) -> Option<(Named, usize)> {
    if let Some(rest) = name.strip_prefix("file://") {
        let path = file_of(rest)?;
        let path = is_there(&path).then_some(path)?;
        return Some((Named { path, line: None, column: None }, name.chars().count()));
    }
    // The whole of it first: a file may really be called `a:1`.
    split(name).into_iter().find_map(|(path, line, column, length)| {
        let path = looked_up(path, folders)?;
        Some((Named { path, line, column }, name[..length].chars().count()))
    })
}

/// The path of a `file://` address, where that is one of this machine's.
pub fn file_of(rest: &str) -> Option<PathBuf> {
    let (host, path) = rest.split_at(rest.find('/')?);
    if !is_this_machine(host) {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut bytes = Vec::with_capacity(path.len());
    let mut left = path.bytes();
    while let Some(byte) = left.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let mut digit = || (left.next()? as char).to_digit(16);
        bytes.push(u8::try_from(digit()? * 16 + digit()?).ok()?);
    }
    let path = String::from_utf8(bytes).ok()?;
    if path.contains('\0') {
        return None;
    }
    // `/C:/x`.
    let is_drive = path.as_bytes().get(2) == Some(&b':');
    let path = if cfg!(windows) && is_drive { &path[1..] } else { &path };
    let path = PathBuf::from(path);
    (path.is_absolute() && !is_elsewhere(&path)).then_some(path)
}

type Split<'a> = (&'a str, Option<usize>, Option<usize>, usize);

/// The ways to read it, each with how many bytes of it that takes.
fn split(name: &str) -> Vec<Split<'_>> {
    let mut all = vec![(name, None, None, name.len())];
    if let Some((path, place)) = name.strip_suffix(')').and_then(|it| it.rsplit_once('(')) {
        let (line, column) = place.split_once(',').unwrap_or((place, ""));
        if let Ok(line) = line.parse() {
            all.push((path, Some(line), column.parse().ok(), name.len()));
        }
    }
    // A colon of its own is a drive's.
    let from = if cfg!(windows) && name.as_bytes().get(1) == Some(&b':') { 2 } else { 0 };
    for (at, _) in name[from..].match_indices(':').map(|(at, it)| (from + at, it)) {
        let mut end = at;
        let mut number = || {
            let rest = name[end..].strip_prefix(':')?;
            let length = rest.bytes().take_while(u8::is_ascii_digit).count();
            // `12px` is no line.
            let ends = rest[length..].chars().next().is_none_or(|it| !is_word(it));
            let number = rest[..length].parse().ok().filter(|_| ends)?;
            end += 1 + length;
            Some(number)
        };
        let line = number();
        let column = line.and_then(|_| number());
        all.push((&name[..at], line, column, end));
    }
    all
}

fn looked_up(path: &str, folders: &Folders) -> Option<PathBuf> {
    if path.is_empty() {
        return None;
    }
    let at_home = path.strip_prefix('~').filter(|it| it.starts_with(is_separator));
    if let Some(rest) = at_home {
        let path = folders.home.as_ref()?.join(rest.trim_start_matches(is_separator));
        return is_there(&path).then_some(path);
    }
    let path = Path::new(path);
    if is_elsewhere(path) {
        return None;
    }
    if path.is_absolute() {
        return is_there(path).then(|| path.components().collect());
    }
    let all = folders.beside.iter().map(|folder| folder.join(path));
    all.into_iter().find(|it| is_there(it)).map(|it| it.components().collect())
}

/// On Windows a path may name another computer, and to look at one there says to it who
/// the person is.
fn is_elsewhere(path: &Path) -> bool {
    let start = path.to_str().unwrap_or_default().as_bytes();
    let is_one = |at: usize| matches!(start.get(at), Some(b'/' | b'\\'));
    cfg!(windows) && is_one(0) && is_one(1)
}

/// A file or a folder: what else there is, a pipe or a device, answers nobody.
fn is_there(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|it| it.is_file() || it.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name in a line, as a pointer going over it finds them.
    fn all(line: &str) -> Vec<String> {
        let mut found = Vec::new();
        for text in line.split(' ') {
            let text: Vec<char> = text.chars().collect();
            let mut last = None;
            for at in 0..text.len() {
                let range = around(&text, at);
                if range.is_some() && range != last {
                    found.extend(range.clone().map(|it| text[it].iter().collect::<String>()));
                }
                last = range;
            }
        }
        found
    }

    #[test]
    fn names_end_where_ghosttys_do() {
        // Its own tests, but for those with a blank in the name.
        for (line, name) in [
            (
                "/Users/ghostty.user/code/../example.py hello",
                "/Users/ghostty.user/code/../example.py",
            ),
            ("first time ../example.py contributor", "../example.py"),
            ("[link](/home/user/ghostty.user/example)", "/home/user/ghostty.user/example"),
            ("app/folder/file.rb:1", "app/folder/file.rb:1"),
            ("modified:   src/config/url.zig", "src/config/url.zig"),
            ("lib/ghostty/terminal.zig:42:10", "lib/ghostty/terminal.zig:42:10"),
            ("some-pkg/src/file.txt more text", "some-pkg/src/file.txt"),
            ("src/foo.c,baz.txt", "src/foo.c"),
            ("open ~/Documents/notes.md please", "~/Documents/notes.md"),
            ("~/.config/ghostty/config", "~/.config/ghostty/config"),
            ("in .github/workflows/ci.yml", ".github/workflows/ci.yml"),
            // And what programs print.
            ("  --> src/main.rs:12:5", "src/main.rs:12:5"),
            ("src/main.rs:12:5: error: no", "src/main.rs:12:5"),
            ("src/main.rs:12:use foo;", "src/main.rs:12:use"),
            ("src/a.ts(3,5): error TS1005", "src/a.ts(3,5)"),
            ("See src/a.rs.", "src/a.rs"),
            ("\"/tmp/x\",", "/tmp/x"),
            ("(./a.go:3:7)", "./a.go:3:7"),
            ("at file:///tmp/a%20b.js", "file:///tmp/a%20b.js"),
            ("/tmp/şoför/日本.txt", "/tmp/şoför/日本.txt"),
        ] {
            assert_eq!(all(line), [name], "{line}");
        }
        assert_eq!(all("a/x.c b/x.c"), ["a/x.c", "b/x.c"]);
    }

    #[test]
    fn nothing_else_is_a_name() {
        for line in [
            "and/or",
            "1/2",
            "application/json",
            "main.rs",
            "main.rs:12",
            "/",
            "//",
            "./",
            "~",
            "a@b.c",
            "...",
            "https:",
            "",
            "::1",
            "- / -",
        ] {
            assert_eq!(all(line), [""; 0], "{line}");
        }
    }

    #[test]
    fn a_long_text_is_read_in_no_time() {
        for part in ["a/", "/a", "a.", "./", "~/", ":/"] {
            let text: Vec<char> = part.chars().cycle().take(16_000).collect();
            let begun = std::time::Instant::now();
            for at in [0, 8_000, 15_999] {
                around(&text, at);
            }
            assert!(begun.elapsed().as_millis() < 500, "{part}: {:?}", begun.elapsed());
        }
    }

    struct Disk {
        root: tempfile::TempDir,
        folders: Folders,
    }

    impl Disk {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let all = root.path();
            for folder in ["shop/src", "home"] {
                std::fs::create_dir_all(all.join(folder)).unwrap();
            }
            for file in ["shop/src/main.rs", "shop/src/a b.rs", "home/notes.md"] {
                std::fs::write(all.join(file), "").unwrap();
            }
            let beside = vec![all.join("shop/src"), all.join("shop")];
            let folders = Folders { beside, home: Some(all.join("home")) };
            Self { root, folders }
        }

        /// The file, its line and its column.
        fn find(&self, name: &str) -> Option<(String, Option<usize>, Option<usize>, usize)> {
            let (named, length) = find(name, &self.folders)?;
            let path = named.path.strip_prefix(self.root.path()).unwrap();
            let path = path.to_string_lossy().replace('\\', "/");
            Some((path, named.line, named.column, length))
        }
    }

    #[test]
    fn a_name_is_looked_for_beside_the_shell_and_then_in_the_checkout() {
        let disk = Disk::new();
        let main = |line, column, length| Some(("shop/src/main.rs".into(), line, column, length));
        assert_eq!(disk.find("./main.rs:3"), main(Some(3), None, 11));
        assert_eq!(disk.find("src/main.rs"), main(None, None, 11));
        assert_eq!(disk.find("src/main.rs:12:5"), main(Some(12), Some(5), 16));
        assert_eq!(disk.find("src/main.rs(12,5)"), main(Some(12), Some(5), 17));
        assert_eq!(disk.find("src/main.rs(12)"), main(Some(12), None, 15));
        // `git grep`, with lines and without.
        assert_eq!(disk.find("src/main.rs:12:use"), main(Some(12), None, 14));
        assert_eq!(disk.find("src/main.rs:12:34px"), main(Some(12), None, 14));
        assert_eq!(disk.find("src/main.rs:use"), main(None, None, 11));
        assert_eq!(disk.find("~/notes.md:7").unwrap().0, "home/notes.md");
        assert_eq!(disk.find("../shop").unwrap().0, "shop/../shop");
        for none in ["src/missing.rs:3", "~x/notes.md", "", ":3", "src/main.rs/x"] {
            assert_eq!(disk.find(none), None, "{none}");
        }
        assert_eq!(find("~/notes.md", &Folders::default()), None);
        let whole = disk.root.path().join("home/notes.md");
        let whole = format!("{}:2", whole.display());
        assert_eq!(find(&whole, &Folders::default()).unwrap().0.line, Some(2));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_may_really_be_called_so() {
        let disk = Disk::new();
        std::fs::write(disk.root.path().join("shop/src/main.rs:1"), "").unwrap();
        assert_eq!(
            disk.find("src/main.rs:1").unwrap(),
            ("shop/src/main.rs:1".into(), None, None, 13)
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_address_of_a_file_is_this_machines() {
        let disk = Disk::new();
        let spaced = disk.root.path().join("shop/src/a b.rs").display().to_string();
        let spaced = format!("file://{}", spaced.replace(' ', "%20"));
        assert_eq!(disk.find(&spaced).unwrap().0, "shop/src/a b.rs");
        assert_eq!(disk.find(&spaced.replace("file://", "file://another.example")), None);
        assert_eq!(file_of("localhost/tmp/x#L3"), Some("/tmp/x".into()));
        for bad in ["", "x", "/tmp/%", "/tmp/%0", "/tmp/%zz", "/tmp/%00", "/tmp/%ff"] {
            assert_eq!(file_of(bad), None, "{bad}");
        }
        // Nobody writes into it, and one who opened it would wait for that.
        assert!(!is_there(Path::new("/dev/null")));
    }

    #[cfg(windows)]
    #[test]
    fn another_computer_isnt_asked() {
        for name in [r"\\server\share\a.rs", "//server/share/a.rs"] {
            assert_eq!(looked_up(name, &Folders::default()), None, "{name}");
        }
        assert_eq!(all(r"C:\shop\a.rs:3"), [r"C:\shop\a.rs:3"]);
        assert_eq!(all(r"src\a.rs:3"), [r"src\a.rs:3"]);
    }
}
