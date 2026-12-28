//! The files: which, in what order, and what of them had no effect.

use crate::config::{Config, Setting};
use crate::keybind::{Binding, Keybinds};
use crate::theme::{Appearance, Theme, bundled_theme};
use crate::value::{Reason, trim, unquoted};
use std::fs::File;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The longest file read, in bytes, and all of them together.
const LONGEST_FILE: u64 = 1 << 20;
const MOST_BYTES: usize = 4 << 20;
/// The files `config-file` may name, one through another.
const MOST_FILES: usize = 64;
/// Ghostty's own: a longer line is one it stops at.
const LONGEST_LINE: usize = 4094;
/// More than this nobody reads.
const MOST_NOT_APPLIED: usize = 1000;

/// Where the files are. It is all said by who asks: nothing here looks for the
/// person's home.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// What `~/` is.
    pub home: Option<PathBuf>,
    /// Ghostty's folders, the later over the earlier: each may have a `config`
    /// and a `config.ghostty`.
    pub folders: Vec<PathBuf>,
    /// The person's themes.
    pub themes: Option<PathBuf>,
    /// Nothing outside this folder is read, whatever a file names and wherever
    /// a link leads: an isolated run's own.
    pub within: Option<PathBuf>,
}

/// Ghostty's name on a Mac: its folder below Application Support.
const BUNDLE: &str = "com.mitchellh.ghostty";

impl Places {
    /// Ghostty's own. `config_home` is `$XDG_CONFIG_HOME`, and on Windows
    /// `%LOCALAPPDATA%` where that is not set; `~/.config` when none.
    pub fn new(home: &Path, config_home: Option<&Path>) -> Self {
        let config_home = config_home.filter(|path| path.is_absolute());
        let folder = config_home.map_or_else(|| home.join(".config"), Path::to_owned);
        let folder = folder.join("ghostty");
        let mut folders = vec![folder.clone()];
        if cfg!(target_os = "macos") {
            folders.push(home.join("Library/Application Support").join(BUNDLE));
        }
        Self {
            home: Some(home.to_owned()),
            folders,
            themes: Some(folder.join("themes")),
            within: None,
        }
    }

    /// The files read first, there or not.
    pub fn files(&self) -> impl Iterator<Item = PathBuf> {
        let names = ["config", "config.ghostty"];
        self.folders.iter().flat_map(move |folder| names.map(|name| folder.join(name)))
    }
}

/// A line that has no effect, and why. For the person to see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotApplied {
    pub file: PathBuf,
    /// From 1; none for what is wrong with the whole file, and for the app's own.
    pub line: Option<usize>,
    /// Empty for a file's.
    pub key: String,
    /// As written, and it may be a secret (`env`): not for a log.
    pub value: String,
    pub reason: Reason,
}

/// What reading gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub config: Config,
    /// In the order of the files.
    pub not_applied: Vec<NotApplied>,
    /// Every file read, the theme's too. Those [`Places::files`] names may
    /// come later.
    pub files: Vec<PathBuf>,
}

/// What the app says it does of what a keybind asks for.
type Performs = Arc<dyn Fn(&Binding) -> bool + Send + Sync>;

/// Reads the configuration, as often as it is asked to.
#[derive(Clone)]
pub struct Reader {
    places: Places,
    keybinds: Keybinds,
    performs: Performs,
    over: Vec<Entry>,
}

impl Reader {
    /// `keybinds` are the app's own, which the files change; `performs` says
    /// which bindings the app can do. The others are among what was not
    /// applied, and their keys stay what they were.
    pub fn new(
        places: Places,
        keybinds: Keybinds,
        performs: impl Fn(&Binding) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self { places, keybinds, performs: Arc::new(performs), over: Vec::new() }
    }

    /// Lines with the last word over all files, in place of those there were:
    /// what a person set in the app itself. `file` is where it stands, for what
    /// is not applied of it. Each is a key and its value and no text, so that a
    /// value can't bring in a line of its own.
    pub fn over(&mut self, file: &Path, lines: impl IntoIterator<Item = (String, String)>) {
        let entry =
            |(key, value)| Entry { file: file.to_owned(), line: 0, key, value: Some(value) };
        self.over = lines.into_iter().map(entry).collect();
    }

    pub fn places(&self) -> &Places {
        &self.places
    }

    /// Reads the files. It waits for the disk.
    pub fn read(&self, appearance: Appearance) -> Loaded {
        let mut reading = Reading { places: &self.places, ..Reading::new() };
        reading.all();
        reading.entries.extend(self.over.iter().cloned());
        let theme = reading.theme();
        let mut setting = Setting {
            config: Config { keybinds: self.keybinds.clone(), ..Config::default() },
            keybinds: &self.keybinds,
            performs: &*self.performs,
            chains: None,
        };
        // Under everything else, wherever the line stands.
        if let Some((entry, theme)) = theme {
            match reading.theme_lines(theme.name(appearance)) {
                Ok(lines) => {
                    for line in lines {
                        reading.set(&mut setting, line, true);
                    }
                }
                Err(reason) => reading.refuse(entry, reason),
            }
            setting.config.theme = Some(theme);
        }
        setting.chains = None;
        for entry in std::mem::take(&mut reading.entries) {
            reading.set(&mut setting, entry, false);
        }
        let config = setting.config;
        let Reading { mut not_applied, files, .. } = reading;
        // The theme's name and the files' are read before the other lines.
        let order = |file: &Path| files.iter().position(|read| read == file);
        not_applied.sort_by_key(|one| (order(&one.file), one.line));
        Loaded { config, not_applied, files }
    }

    /// Reads them again, and says which keys have other values than `before`.
    pub fn reload(&self, before: &Loaded, appearance: Appearance) -> (Loaded, Vec<&'static str>) {
        let now = self.read(appearance);
        let changed = before.config.differences(&now.config);
        (now, changed)
    }
}

/// A line that sets something.
#[derive(Clone, Debug)]
struct Entry {
    file: PathBuf,
    /// From 1; 0 for the app's own.
    line: usize,
    key: String,
    value: Option<String>,
}

struct Reading<'a> {
    places: &'a Places,
    entries: Vec<Entry>,
    not_applied: Vec<NotApplied>,
    files: Vec<PathBuf>,
    bytes: usize,
}

/// Why a file wasn't read.
enum Unread {
    Missing,
    Because(Reason),
}

static NOWHERE: Places = Places { home: None, folders: Vec::new(), themes: None, within: None };

impl Reading<'_> {
    fn new() -> Self {
        Self {
            places: &NOWHERE,
            entries: Vec::new(),
            not_applied: Vec::new(),
            files: Vec::new(),
            bytes: 0,
        }
    }

    /// The files that are always read, then those they name, then those these
    /// name: as Ghostty, so that a file named has the last word over the file
    /// that names it.
    fn all(&mut self) {
        for file in self.places.files() {
            match self.text(&file) {
                Ok(text) => {
                    let entries = self.lines(&file, &text);
                    self.entries.extend(entries);
                }
                Err(Unread::Missing) => {}
                Err(Unread::Because(reason)) => self.refuse_file(file, reason),
            }
        }
        let mut from = 0;
        let mut included: Vec<PathBuf> = Vec::new();
        while from < self.entries.len() {
            let named = Self::named(&self.entries[from..]);
            from = self.entries.len();
            for entry in named {
                if let Err(reason) = self.include(&entry, &mut included) {
                    self.refuse(entry, reason);
                }
            }
        }
    }

    /// The files these lines name; an empty one forgets those before it.
    fn named(entries: &[Entry]) -> Vec<Entry> {
        let mut named: Vec<Entry> = Vec::new();
        for entry in entries.iter().filter(|entry| entry.key == "config-file") {
            if entry.value.as_deref() == Some("") {
                named.clear();
            } else {
                named.push(entry.clone());
            }
        }
        named
    }

    fn include(&mut self, entry: &Entry, included: &mut Vec<PathBuf>) -> Result<(), Reason> {
        let Some(value) = &entry.value else { return Err(Reason::bad("it needs a value")) };
        let (value, optional) = match value.strip_prefix('?') {
            Some(value) => (value, true),
            None => (value.as_str(), false),
        };
        // In `?"a file"` the quotes are still there.
        let path = unquoted(value);
        if path.is_empty() {
            return Ok(());
        }
        let path = self.path(path, entry.file.parent());
        // However it is written, one file has one name.
        let name = path.canonicalize().unwrap_or_else(|_| path.clone());
        if included.contains(&name) {
            return Err(Reason::File("read already: files can't name each other in a ring".into()));
        }
        if included.len() == MOST_FILES {
            return Err(Reason::File(format!("more than {MOST_FILES} files")));
        }
        included.push(name);
        match self.text(&path) {
            Ok(text) => {
                let entries = self.lines(&path, &text);
                self.entries.extend(entries);
                Ok(())
            }
            Err(Unread::Missing) if optional => Ok(()),
            Err(Unread::Missing) => Err(Reason::File("there is no such file".into())),
            Err(Unread::Because(reason)) => Err(reason),
        }
    }

    /// `~/` is home, and anything not from the root is beside the file.
    fn path(&self, text: &str, beside: Option<&Path>) -> PathBuf {
        let home = text.strip_prefix("~/").zip(self.places.home.as_deref());
        match home {
            Some((rest, home)) => home.join(rest),
            None => beside.unwrap_or(Path::new("")).join(text),
        }
    }

    /// Where a picture is. Nobody opens it here, and that there is none is for
    /// whoever does: it may come later.
    fn picture(&self, named: &str, beside: Option<&Path>) -> Result<String, Reason> {
        let path = self.path(unquoted(named.strip_prefix('?').unwrap_or(named)), beside);
        if let Some(within) = &self.places.within {
            let real = |path: &Path| path.canonicalize().ok();
            if real(&path).zip(real(within)).is_none_or(|(path, home)| !path.starts_with(home)) {
                return Err(Reason::File("outside this isolated run, or not there".into()));
            }
        }
        path.into_os_string().into_string().map_err(|_| Reason::bad("not UTF-8"))
    }

    fn text(&mut self, path: &Path) -> Result<String, Unread> {
        let failed = |error: std::io::Error| match error.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Unread::Missing,
            _ => Unread::Because(Reason::File(format!("it can't be read: {error}"))),
        };
        let because = |why: &str| Unread::Because(Reason::File(why.into()));
        let real = path.canonicalize().map_err(failed)?;
        if let Some(within) = &self.places.within {
            let within = within.canonicalize().map_err(failed)?;
            if !real.starts_with(&within) {
                return Err(because("outside this isolated run, which reads nothing there"));
            }
        }
        // Before it is opened: a pipe would be waited for.
        let found = real.metadata().map_err(failed)?;
        if !found.is_file() {
            return Err(because("not a file"));
        }
        let mut bytes = Vec::new();
        let file = File::open(&real).map_err(failed)?;
        file.take(LONGEST_FILE + 1).read_to_end(&mut bytes).map_err(failed)?;
        if bytes.len() as u64 > LONGEST_FILE {
            return Err(because("longer than 1 MB"));
        }
        self.bytes += bytes.len();
        if self.bytes > MOST_BYTES {
            return Err(because("more than 4 MB with the files before it"));
        }
        if !self.files.iter().any(|read| read == path) {
            self.files.push(path.to_owned());
        }
        Ok(match String::from_utf8(bytes) {
            Ok(text) => text,
            // Told line by line, by the character it leaves.
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    }

    fn lines(&mut self, file: &Path, text: &str) -> Vec<Entry> {
        let mut entries = Vec::new();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (at, line) in text.split('\n').enumerate() {
            let long = line.len() > LONGEST_LINE;
            let line = line.trim_matches([' ', '\t', '\r']);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = match line.split_once('=') {
                Some((key, value)) => (trim(key), Some(unquoted(trim(value)))),
                None => (line, None),
            };
            let shown = |text: &str| text.chars().take(200).collect::<String>();
            let refused = if long {
                Some(format!("longer than {LONGEST_LINE} bytes"))
            } else if line.contains('\u{fffd}') {
                Some("not UTF-8".to_owned())
            } else {
                None
            };
            let entry = Entry {
                file: file.to_owned(),
                line: at + 1,
                key: if refused.is_some() { shown(key) } else { key.to_owned() },
                value: value.map(|value| match refused {
                    Some(_) => shown(value),
                    None => value.to_owned(),
                }),
            };
            match refused {
                Some(why) => self.refuse(entry, Reason::bad(why)),
                None => entries.push(entry),
            }
        }
        entries
    }

    /// The last theme named, once those that are none are told of.
    fn theme(&mut self) -> Option<(Entry, Theme)> {
        let mut theme = None;
        let mut wrong = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.key == "theme") {
            match entry.value.as_deref().map(Theme::parse) {
                Some(Ok(Theme::One(name))) if name.is_empty() => theme = None,
                Some(Ok(named)) => theme = Some((entry.clone(), named)),
                Some(Err(reason)) => wrong.push((entry.clone(), reason)),
                None => wrong.push((entry.clone(), Reason::bad("it needs a value"))),
            }
        }
        for (entry, reason) in wrong {
            self.refuse(entry, reason);
        }
        theme
    }

    /// A full path is that file and no other. A name is looked for among the
    /// person's themes, then among Ghostty's, and is never a way out of them.
    fn theme_lines(&mut self, name: &str) -> Result<Vec<Entry>, Reason> {
        let missing = || Reason::File(format!("there is no theme called {name}"));
        let full = Path::new(name).is_absolute() || name.starts_with("~/");
        if full {
            let path = self.path(name, None);
            return match self.text(&path) {
                Ok(text) => Ok(self.lines(&path, &text)),
                Err(Unread::Missing) => Err(missing()),
                Err(Unread::Because(reason)) => Err(reason),
            };
        }
        let mut parts = Path::new(name).components();
        let single = matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None));
        if !single || name.contains(['/', std::path::MAIN_SEPARATOR]) {
            return Err(Reason::bad("a theme is a name, or the full path of a file"));
        }
        if let Some(themes) = &self.places.themes {
            let path = themes.join(name);
            match self.text(&path) {
                Ok(text) => return Ok(self.lines(&path, &text)),
                Err(Unread::Missing) => {}
                // One of Ghostty's may still have the name.
                Err(Unread::Because(reason)) => self.refuse_file(path, reason),
            }
        }
        let theme = bundled_theme(name).ok_or_else(missing)?;
        let entry = |(at, (key, value)): (usize, (&str, String))| Entry {
            file: PathBuf::from(theme.name),
            line: at + 1,
            key: key.to_owned(),
            value: Some(value),
        };
        Ok(theme.lines().enumerate().map(entry).collect())
    }

    fn set(&mut self, setting: &mut Setting, entry: Entry, theme: bool) {
        let picture =
            entry.value.as_deref().filter(|it| entry.key == "background-image" && !it.is_empty());
        let result = if let Some(picture) = picture {
            let picture = self.picture(picture, entry.file.parent());
            picture.and_then(|it| setting.set(&entry.key, Some(&it)))
        } else if theme && matches!(entry.key.as_str(), "theme" | "config-file") {
            Err(Reason::bad("a theme can't name another file"))
        } else {
            setting.set(&entry.key, entry.value.as_deref())
        };
        if let Err(reason) = result {
            self.refuse(entry, reason);
        }
    }

    fn refuse(&mut self, entry: Entry, reason: Reason) {
        let Entry { file, line, key, value } = entry;
        let value = value.unwrap_or_default();
        let line = (line > 0).then_some(line);
        self.add(NotApplied { file, line, key, value, reason });
    }

    fn refuse_file(&mut self, file: PathBuf, reason: Reason) {
        let (key, value) = (String::new(), String::new());
        self.add(NotApplied { file, line: None, key, value, reason });
    }

    fn add(&mut self, one: NotApplied) {
        if self.not_applied.len() < MOST_NOT_APPLIED {
            self.not_applied.push(one);
        }
    }
}
