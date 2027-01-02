//! Linux: the desktop entries, <https://specifications.freedesktop.org/desktop-entry-spec/>,
//! which of them is for what kind of file, `mimeapps.list`, and what kind a file is by
//! its name, from the shared MIME database. Only what is read: nothing is asked of a
//! desktop, so it is the same on all of them.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Offered, Opener};

/// More than any of these files has.
const LARGEST: u64 = 8 << 20;
/// How far kinds are followed to those they are one of.
const DEEPEST: usize = 8;

/// Where all of it is, the person's own first.
struct Places {
    data: Vec<PathBuf>,
    config: Vec<PathBuf>,
}

impl Places {
    /// By the variables of the desktop, or else where they say that it is.
    fn of(get: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Self {
        let list = |own: &str, own_else: &str, all: &str, all_else: &str| {
            let full = |it: PathBuf| Some(it).filter(|it| it.is_absolute());
            let own = get(own).map(PathBuf::from).and_then(full);
            let own = own.or_else(|| Some(home.as_ref()?.join(own_else)));
            let all = get(all).filter(|it| !it.is_empty()).unwrap_or_else(|| all_else.into());
            let all: Vec<PathBuf> = std::env::split_paths(&all).filter_map(full).collect();
            own.into_iter().chain(all).collect()
        };
        Self {
            data: list(
                "XDG_DATA_HOME",
                ".local/share",
                "XDG_DATA_DIRS",
                "/usr/local/share:/usr/share",
            ),
            config: list("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg"),
        }
    }

    fn here() -> Self {
        Self::of(|name| std::env::var_os(name), std::env::home_dir())
    }
}

/// A desktop entry that can be given a file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    id: String,
    name: String,
    exec: String,
    icon: Option<String>,
    kinds: Vec<String>,
    place: PathBuf,
}

fn text(file: &Path) -> Option<String> {
    let about = fs::metadata(file).ok()?;
    let is_one = about.is_file() && about.len() <= LARGEST;
    is_one
        .then(|| fs::read(file).ok())
        .flatten()
        .map(|it| String::from_utf8_lossy(&it).into_owned())
}

/// The keys of the group called `name`, in a file of this form. The first of two counts.
fn group(text: &str, name: &str) -> HashMap<String, String> {
    let mut keys = HashMap::new();
    let mut is_it = false;
    for line in text.lines().map(str::trim) {
        if let Some(group) = line.strip_prefix('[').and_then(|it| it.strip_suffix(']')) {
            is_it = group == name;
        } else if let Some((key, value)) = line.split_once('=').filter(|_| is_it) {
            let key = key.trim_end();
            if !key.starts_with('#') {
                keys.entry(key.to_owned()).or_insert_with(|| value.trim_start().to_owned());
            }
        }
    }
    keys
}

/// `\s`, `\n` and their like, as the form has them in any text.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match (char, char == '\\') {
            (_, true) => match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') | None => out.push('\\'),
                Some(other) => out.extend(['\\', other]),
            },
            (char, false) => out.push(char),
        }
    }
    out
}

impl Entry {
    /// `Err` for one that takes the place of another of its name, and is none.
    fn read(id: &str, place: &Path, text: &str, language: &str) -> Option<Self> {
        let keys = group(text, "Desktop Entry");
        let is = |key: &str| keys.get(key).is_some_and(|it| it == "true");
        let of = |key: &str| keys.get(key).map(|it| unescaped(it)).filter(|it| !it.is_empty());
        if keys.get("Type").map(String::as_str) != Some("Application") || is("Hidden") {
            return None;
        }
        // Hidden from the menus is one that opens files all the same; one in a terminal
        // would need one.
        let exec = of("Exec").filter(|_| !is("Terminal"))?;
        if !["%f", "%F", "%u", "%U"].iter().any(|it| exec.contains(it)) {
            return None;
        }
        // `tr_TR.UTF-8`: `Name[tr_TR]`, or else `Name[tr]`.
        let whole = language.split(['.', '@']).next().unwrap_or_default();
        let short = whole.split('_').next().unwrap_or_default();
        let named = [whole, short].into_iter().find_map(|it| of(&format!("Name[{it}]")));
        Some(Self {
            id: id.to_owned(),
            name: named.or_else(|| of("Name"))?,
            exec,
            icon: of("Icon"),
            kinds: of("MimeType").unwrap_or_default().split(';').map(str::to_owned).collect(),
            place: place.to_owned(),
        })
    }

    /// The program and its arguments, for a file.
    fn command(&self, file: &Path) -> Option<Vec<OsString>> {
        let mut words: Vec<OsString> = Vec::new();
        for word in split(&self.exec)? {
            match &*word {
                "%f" | "%F" => words.push(file.into()),
                "%u" | "%U" => words.push(uri(file).into()),
                "%i" => {
                    if let Some(icon) = &self.icon {
                        words.extend(["--icon".into(), icon.into()]);
                    }
                }
                word => words.push(self.filled(word, file)),
            }
        }
        words.first().is_some_and(|it| !it.is_empty()).then_some(words)
    }

    /// Inside a word a file may stand too: `--open=%f`. What isn't known is nothing.
    fn filled(&self, word: &str, file: &Path) -> OsString {
        let mut out = OsString::new();
        let mut rest = word;
        while let Some((before, after)) = rest.split_once('%') {
            out.push(before);
            let mut chars = after.chars();
            match chars.next() {
                Some('%') => out.push("%"),
                Some('f' | 'F') => out.push(file),
                Some('u' | 'U') => out.push(uri(file)),
                Some('c') => out.push(&self.name),
                Some('k') => out.push(&self.place),
                _ => {}
            }
            rest = chars.as_str();
        }
        out.push(rest);
        out
    }
}

/// The words of an `Exec`, with its own way of quoting. None for one that is wrong.
fn split(exec: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = exec.chars();
    while let Some(char) = chars.next() {
        match char {
            ' ' | '\t' | '\n' => words.extend(word.take()),
            '"' => {
                let word = word.get_or_insert_with(String::new);
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next()?),
                        char => word.push(char),
                    }
                }
            }
            char => word.get_or_insert_with(String::new).push(char),
        }
    }
    words.extend(word);
    Some(words)
}

fn uri(file: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in file.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                uri.push(char::from(*byte));
            }
            byte => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// All that are installed, by their ids: `kde/kate.desktop` is `kde-kate.desktop`. The
/// person's own comes before the system's of that name, also to say there is none.
fn entries(places: &Places, language: &str) -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for top in places.data.iter().map(|it| it.join("applications")) {
        let mut folders = vec![(top, String::new(), 0)];
        while let Some((folder, before, depth)) = folders.pop() {
            for one in fs::read_dir(&folder).into_iter().flatten().flatten() {
                let (place, name) = (one.path(), one.file_name().to_string_lossy().into_owned());
                let id = format!("{before}{name}");
                if place.is_dir() {
                    if depth < DEEPEST {
                        folders.push((place, format!("{id}-"), depth + 1));
                    }
                } else if name.ends_with(".desktop") && seen.insert(id.clone()) {
                    let entry = text(&place).and_then(|it| Entry::read(&id, &place, &it, language));
                    entries.extend(entry);
                }
            }
        }
    }
    entries
}

/// The kind of a file by its name, and those that kind is one of.
fn kinds(places: &Places, file: &Path) -> Vec<String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut best: Option<(u32, usize, String)> = None;
    for globs in places.data.iter().filter_map(|it| text(&it.join("mime/globs2"))) {
        for line in globs.lines().filter(|it| !it.starts_with('#')) {
            let mut parts = line.splitn(4, ':');
            let (Some(weight), Some(kind), Some(glob)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let is_exact = parts.next().is_some_and(|flags| flags.split(',').any(|it| it == "cs"));
            let same = |one: &str, other: &str| match is_exact {
                true => one == other,
                false => one.eq_ignore_ascii_case(other),
            };
            let fits = match glob.strip_prefix('*') {
                Some(end) if !end.contains(['*', '?', '[']) => {
                    let start = name.len().checked_sub(end.len());
                    start.and_then(|at| name.get(at..)).is_some_and(|it| same(it, end))
                }
                _ => same(&name, glob),
            };
            let Some(weight) = weight.parse().ok().filter(|_| fits) else { continue };
            if best.as_ref().is_none_or(|it| (it.0, it.1) < (weight, glob.len())) {
                best = Some((weight, glob.len(), kind.to_owned()));
            }
        }
    }
    // Whoever asks has a text more often than not: `Makefile`, `.env`.
    let mut kinds = vec![best.map_or_else(|| "text/plain".to_owned(), |it| it.2)];
    let above: Vec<String> =
        places.data.iter().filter_map(|it| text(&it.join("mime/subclasses"))).collect();
    for at in 0..DEEPEST {
        let Some(kind) = kinds.get(at).cloned() else { break };
        let pairs = above.iter().flat_map(|it| it.lines()).filter_map(|it| it.split_once(' '));
        for (_, above) in pairs.filter(|it| it.0 == kind) {
            if !kinds.iter().any(|it| it == above) {
                kinds.push(above.to_owned());
            }
        }
    }
    if kinds[0].starts_with("text/") && !kinds.iter().any(|it| it == "text/plain") {
        kinds.push("text/plain".into());
    }
    kinds
}

/// What the person and the system say of kinds and programs.
#[derive(Default)]
struct Said {
    default: Option<String>,
    added: HashSet<String>,
    removed: HashSet<String>,
}

fn said(places: &Places, kinds: &[String], is_there: impl Fn(&str) -> bool) -> Said {
    let mut said = Said::default();
    let of_the_data = places.data.iter().map(|it| it.join("applications"));
    let files = places.config.iter().cloned().chain(of_the_data);
    let files: Vec<String> = files.filter_map(|it| text(&it.join("mimeapps.list"))).collect();
    let ids = |text: &str, name: &str, kind: &str| -> Vec<String> {
        let ids = group(text, name).remove(kind).unwrap_or_default();
        ids.split(';').filter(|it| !it.is_empty()).map(str::to_owned).collect()
    };
    for kind in kinds {
        for text in &files {
            let default =
                ids(text, "Default Applications", kind).into_iter().find(|it| is_there(it));
            said.default = said.default.take().or(default);
            // The first that says something of a program has said it.
            for id in ids(text, "Added Associations", kind) {
                if !said.removed.contains(&id) {
                    said.added.insert(id);
                }
            }
            for id in ids(text, "Removed Associations", kind) {
                if !said.added.contains(&id) {
                    said.removed.insert(id);
                }
            }
        }
    }
    said
}

fn opener(entry: &Entry) -> Opener {
    Opener { id: entry.id.clone(), name: entry.name.clone(), place: entry.place.clone() }
}

fn found(places: &Places, language: &str, file: &Path, editors: &[&str]) -> (Vec<Opener>, Offered) {
    let entries = entries(places, language);
    let by_id = |id: &str| entries.iter().find(|it| it.id == id);
    let kinds = kinds(places, file);
    let said = said(places, &kinds, |id| by_id(id).is_some());
    let opens = |it: &&Entry| {
        let is_its = it.kinds.iter().any(|kind| kinds.contains(kind));
        said.added.contains(&it.id) || is_its && !said.removed.contains(&it.id)
    };
    let editors = editors.iter().filter_map(|id| by_id(id)).map(opener).collect();
    let default = said.default.as_deref().and_then(by_id);
    let all = entries.iter().filter(opens).chain(default).map(opener).collect();
    (editors, Offered { all, default: default.map(|it| it.id.clone()) })
}

fn language() -> String {
    let of = |name| std::env::var(name).ok().filter(|it| !it.is_empty());
    ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(of).unwrap_or_default()
}

pub(super) fn of(file: &Path, editors: &[&str]) -> (Vec<Opener>, Offered) {
    found(&Places::here(), &language(), file, editors)
}

pub(super) fn named(id: &str) -> Option<Opener> {
    entries(&Places::here(), &language()).iter().find(|it| it.id == id).map(opener)
}

pub(super) fn at(place: &Path) -> Option<Opener> {
    let id = place.file_name()?.to_str()?;
    Entry::read(id, place, &text(place)?, &language()).as_ref().map(opener)
}

pub(super) fn open(file: &Path, with: &Opener) -> Result<(), String> {
    let entry = text(&with.place).and_then(|it| Entry::read(&with.id, &with.place, &it, ""));
    let entry = entry.ok_or("it isn't installed any more")?;
    let words = entry.command(file).ok_or("its desktop entry has no command to start")?;
    started(&words)
}

/// On its own from then on, whatever becomes of this app: in a group of its own, with
/// nothing of the terminal this one may have been started in.
fn started(words: &[OsString]) -> Result<(), String> {
    let environment = crate::environment::persons(crate::process::Environment::inherited());
    let mut command = Command::new(&words[0]);
    command
        .args(&words[1..])
        .env_clear()
        .envs(environment.iter())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    // Somebody has to hear of its end, or it stays in the list of programs.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The desktop's file manager by its `FileManager1` interface, which selects the file;
/// where none answers, the folder opened as any other file is.
pub(super) fn reveal(file: &Path) -> Result<(), String> {
    let shown = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--type=method_call",
            "--dest=org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
        ])
        .arg(format!("array:string:{}", file_url(file)))
        .arg("string:")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if shown.is_ok_and(|it| it.success()) {
        return Ok(());
    }
    let folder = file.parent().unwrap_or(file);
    started(&[OsString::from("xdg-open"), folder.as_os_str().to_owned()])
}

/// `file://` and the path, each byte but the unreserved and `/` written as `%XX`.
fn file_url(file: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let mut out = String::from("file://");
    for byte in file.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(char::from(*byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(super) fn ask(_: &Path) -> Result<(), String> {
    Err("Linux has no such question".into())
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn a_file_as_an_address() {
        let it = super::file_url(std::path::Path::new("/home/a b/ç#.txt"));
        assert_eq!(it, "file:///home/a%20b/%C3%A7%23.txt");
    }

    use std::ffi::OsStr;

    use super::*;

    /// A desktop of the test's own.
    struct Desk(tempfile::TempDir);

    impl Desk {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn has(&self, path: &str, text: &str) -> &Self {
            let path = self.0.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            self
        }

        fn app(&self, path: &str, name: &str, more: &str) -> &Self {
            let text = format!("[Desktop Entry]\nType=Application\nName={name}\n{more}\n");
            self.has(path, &text)
        }

        fn places(&self) -> Places {
            let of = |it: &[&str]| it.iter().map(|it| self.0.path().join(it)).collect();
            Places { data: of(&["own", "all"]), config: of(&["config", "etc"]) }
        }

        fn found(
            &self,
            file: &str,
            editors: &[&str],
        ) -> (Vec<String>, Vec<String>, Option<String>) {
            let (editors, offered) = found(&self.places(), "tr_TR.UTF-8", Path::new(file), editors);
            let ids = |all: Vec<Opener>| {
                let mut ids: Vec<_> = all.into_iter().map(|it| it.id).collect();
                ids.sort();
                ids.dedup();
                ids
            };
            (ids(editors), ids(offered.all), offered.default)
        }
    }

    #[test]
    fn where_it_is_looked_for() {
        let home = Some(PathBuf::from("/home/ada"));
        let places = Places::of(|_| None, home.clone());
        let of = |all: &[&str]| all.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(places.data, of(&["/home/ada/.local/share", "/usr/local/share", "/usr/share"]));
        assert_eq!(places.config, of(&["/home/ada/.config", "/etc/xdg"]));
        let get = |name: &str| match name {
            "XDG_DATA_HOME" => Some("/d".into()),
            "XDG_DATA_DIRS" => Some("/a:relative:/b".into()),
            _ => None,
        };
        assert_eq!(Places::of(get, home).data, of(&["/d", "/a", "/b"]));
    }

    #[test]
    fn an_entry() {
        let read = |text: &str, language: &str| {
            Entry::read("a.desktop", Path::new("/x/a.desktop"), text, language)
        };
        let text = "# A note\n[Desktop Entry]\nType=Application\nName=Text Editor\n\
                    Name[tr]=Metin Düzenleyici\nExec=edit %U\nMimeType=text/plain;text/x-c;\n\
                    [Desktop Action new]\nName=New\nExec=other %f\n";
        let entry = read(text, "tr_TR.UTF-8").unwrap();
        assert_eq!((&*entry.name, &*entry.exec), ("Metin Düzenleyici", "edit %U"));
        assert_eq!(read(text, "de_DE").unwrap().name, "Text Editor");
        assert_eq!(read(text, "").unwrap().name, "Text Editor");
        for (from, to) in [
            ("Type=Application", "Type=Link"),
            ("Exec=edit %U", "Exec=edit"),
            ("Exec=edit %U", "Exec=edit %U\nTerminal=true"),
            ("Exec=edit %U", "Exec=edit %U\nHidden=true"),
        ] {
            assert_eq!(read(&text.replace(from, to), ""), None, "{to}");
        }
    }

    #[test]
    fn what_is_started() {
        let of = |exec: &str, file: &str| {
            let entry = Entry {
                id: "a".into(),
                name: "An Editor".into(),
                exec: exec.into(),
                icon: Some("edit".into()),
                kinds: Vec::new(),
                place: "/x/a.desktop".into(),
            };
            let words = entry.command(Path::new(file))?;
            Some(words.into_iter().map(|it| it.into_string().unwrap()).collect::<Vec<_>>())
        };
        let is = |words: &[&str]| Some(words.iter().map(|it| (*it).to_owned()).collect());
        assert_eq!(of("edit --new %F", "/a b.rs"), is(&["edit", "--new", "/a b.rs"]));
        assert_eq!(of("edit %U", "/ş b.rs"), is(&["edit", "file:///%C5%9F%20b.rs"]));
        assert_eq!(
            of("\"/opt/My Editor/bin\" \"a \\\"b\\\" \\$c\" %f", "/x"),
            is(&["/opt/My Editor/bin", "a \"b\" $c", "/x"])
        );
        assert_eq!(
            of("env A=%c edit %i --at=%f 100%% %d", "/x"),
            is(&["env", "A=An Editor", "edit", "--icon", "edit", "--at=/x", "100%", ""])
        );
        assert_eq!(of("edit \"unclosed %f", "/x"), None);
        // No shell reads it: a name is a name.
        assert_eq!(of("edit %f", "/$(touch x); y"), is(&["edit", "/$(touch x); y"]));
    }

    #[test]
    fn which_open_a_file() {
        let desk = Desk::new();
        desk.has("all/mime/globs2", "# a\n50:text/x-c:*.c:cs\n50:text/rust:*.rs\n80:text/x-cmake:CMakeLists.txt\n50:text/plain:*.txt\n50:image/png:*.png\n")
            .has("all/mime/subclasses", "text/rust text/plain\nimage/svg+xml application/xml\n")
            .app("all/applications/gedit.desktop", "gedit", "Exec=gedit %U\nMimeType=text/plain;")
            .app("all/applications/kde/kate.desktop", "Kate", "Exec=kate %U\nMimeType=text/plain;")
            .app("all/applications/rust.desktop", "Rusty", "Exec=rusty %f\nMimeType=text/rust;")
            .app("all/applications/png.desktop", "Pictures", "Exec=png %f\nMimeType=image/png;")
            .app("all/applications/vim.desktop", "Vim", "Exec=vim %F\nTerminal=true\nMimeType=text/plain;")
            .app("all/applications/code.desktop", "Code", "Exec=code %F\nMimeType=x/y;");
        let all = ["gedit.desktop", "kde-kate.desktop", "rust.desktop"].map(str::to_owned);
        let (editors, opens, default) = desk.found("/w/a.rs", &["code.desktop", "none.desktop"]);
        assert_eq!((editors, opens, default), (vec!["code.desktop".into()], all.to_vec(), None));
        assert_eq!(desk.found("/w/a.png", &[]).1, ["png.desktop"]);
        // A name of its own, and one that nobody knows.
        assert_eq!(desk.found("/w/CMakeLists.txt", &[]).1, all[..2]);
        assert_eq!(desk.found("/w/Makefile", &[]).1, all[..2]);
        // What the person says goes first, and their own entry says that there is none.
        desk.has("config/mimeapps.list", "[Default Applications]\ntext/rust=gone.desktop;kde-kate.desktop;\n[Removed Associations]\ntext/plain=gedit.desktop;\n[Added Associations]\ntext/rust=png.desktop;\n")
            .has("all/applications/mimeapps.list", "[Default Applications]\ntext/rust=rust.desktop\n")
            .app("own/applications/rust.desktop", "Rusty", "Hidden=true");
        let (_, opens, default) = desk.found("/w/a.rs", &[]);
        assert_eq!(opens, ["kde-kate.desktop", "png.desktop"]);
        assert_eq!(default.as_deref(), Some("kde-kate.desktop"));
    }

    /// With a program of the test's own, which writes down what it was given.
    #[test]
    fn it_is_started_with_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let (told, file) = (folder.path().join("told"), folder.path().join("a b.txt"));
        let line = "printf '%s|' \"$@\" > \"$0.new\"; mv \"$0.new\" \"$0\"";
        let words = [OsStr::new("/bin/sh"), OsStr::new("-c"), OsStr::new(line), told.as_os_str()];
        let words: Vec<OsString> =
            words.into_iter().chain([file.as_os_str()]).map(ToOwned::to_owned).collect();
        started(&words).unwrap();
        let begun = std::time::Instant::now();
        while !told.exists() {
            assert!(begun.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(fs::read_to_string(&told).unwrap(), format!("{}|", file.display()));
        assert!(started(&["/no/such/program".into()]).is_err());
    }
}
