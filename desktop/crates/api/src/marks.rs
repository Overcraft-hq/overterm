//! Which environments are production (Swift's `APIEnvironmentMarks` and
//! `APIEnvironmentClass`): only those the person marked, never one whose name
//! says it; kept in Overterm's own folder (`api-environments.json`, Swift's
//! file), never in the collection. By the collection's name and the
//! environment's, so a mark holds in every worktree of the checkout.
//!
//! A file that can't be read doesn't say that nothing is marked: until the person
//! begins the marks anew every environment counts as production.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use overterm_api::import::{Json, parse_json, serialized};
use overterm_platform::kept;
use overterm_window::{Corner, Workspace};

/// The methods that only read: sent to production without a question.
pub const READ_METHODS: [&str; 3] = ["GET", "HEAD", "OPTIONS"];

pub fn reads(method: &str) -> bool {
    READ_METHODS.contains(&method.to_uppercase().as_str())
}

/// How a production environment is named wherever it is asked. `is_read`: the marks are,
/// and it isn't only taken for one.
pub fn scope(environment: &str, collection: &str, is_read: bool) -> String {
    let which = format!("environment “{environment}” · collection “{collection}”");
    if is_read {
        format!("PRODUCTION · {which}")
    } else {
        format!("PRODUCTION? · {which} · your production marks can’t be read")
    }
}

fn key(collection: &str, environment: &str) -> String {
    format!("{collection}\u{0}{environment}")
}

/// The marks, read at the first question and written as they change.
#[derive(Debug)]
pub struct Marks {
    pub(crate) file: PathBuf,
    marked: Option<BTreeSet<String>>,
}

impl Marks {
    pub fn new(file: PathBuf) -> Self {
        Self { file, marked: None }
    }

    /// `None`: the file can't be read. It is tried again each time, for it may be mended.
    fn load(&mut self) -> Option<&BTreeSet<String>> {
        if self.marked.is_none() {
            self.marked = read(&self.file);
        }
        self.marked.as_ref()
    }

    pub fn is_read(&mut self) -> bool {
        self.load().is_some()
    }

    /// Every one is while the marks can't be read.
    pub fn is_marked(&mut self, environment: &str, collection: &str) -> bool {
        self.load().is_none_or(|it| it.contains(&key(collection, environment)))
    }

    /// Where marks couldn't be read they are begun anew with this one alone, and the file
    /// lies beside the new one: where, if so.
    pub fn set(
        &mut self,
        on: bool,
        environment: &str,
        collection: &str,
    ) -> io::Result<Option<PathBuf>> {
        let key = key(collection, environment);
        let read = self.load().cloned();
        if read.as_ref().is_some_and(|it| it.contains(&key) == on) {
            return Ok(None);
        }
        let aside = match read {
            Some(_) => None,
            None => Some(kept::set_aside(&self.file, now())?),
        };
        let mut all = read.unwrap_or_default();
        if on {
            all.insert(key);
        } else {
            all.remove(&key);
        }
        kept::write(&self.file, written(&all).as_bytes())?;
        self.marked = Some(all);
        Ok(aside)
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |it| it.as_secs())
}

/// `None` where there is a file, and not one that says which are marked.
fn read(file: &Path) -> Option<BTreeSet<String>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(BTreeSet::new()),
        Err(_) => return None,
    };
    let list = parse_json(&text)?;
    let list = list.get("production")?.strings()?;
    Some(list.into_iter().map(str::to_owned).collect())
}

/// As Swift's JSONEncoder writes it, pretty and sorted.
fn written(all: &BTreeSet<String>) -> String {
    if all.is_empty() {
        return "{\n  \"production\" : [\n\n  ]\n}".into();
    }
    let items: Vec<String> =
        all.iter().map(|it| format!("    {}", serialized(&Json::String(it.clone())))).collect();
    format!("{{\n  \"production\" : [\n{}\n  ]\n}}", items.join(",\n"))
}

/// What the environment chip says: the environment Send uses, and that it is
/// production where it is.
pub fn chip_words(
    hub: &gpui::Entity<crate::hub::Apis>,
    collection: &overterm_api::collection::Collection,
    cx: &gpui::App,
) -> String {
    let hub = hub.read(cx);
    match hub.environment(collection) {
        Some(name) if !hub.are_marks_read() => format!("{name} · Marks Not Read"),
        Some(name) if hub.is_marked(&name, collection) => format!("{name} · Production"),
        Some(name) => name,
        None => "No Environment".into(),
    }
}

/// The environment menu's mark: the environment picked marked production,
/// or the mark taken off. Where the marks can't be read, they are begun anew.
pub fn mark_entries(
    hub: &gpui::Entity<crate::hub::Apis>,
    collection: &overterm_api::collection::Collection,
    cx: &gpui::App,
) -> Vec<overterm_window::Entry> {
    let Some(name) = hub.read(cx).environment(collection) else { return Vec::new() };
    let items = if !hub.read(cx).are_marks_read() {
        vec![
            (true, format!("Begin Marks Anew: “{name}” Is Production")),
            (false, "Begin Marks Anew: Nothing Is Production".to_owned()),
        ]
    } else if hub.read(cx).is_marked(&name, collection) {
        vec![(false, format!("“{name}” Isn’t Production"))]
    } else {
        vec![(true, format!("Mark “{name}” as Production"))]
    };
    let item = |(on, label): (bool, String)| {
        let (hub, collection, name) = (hub.clone(), collection.clone(), name.clone());
        overterm_window::Entry::Item(overterm_window::MenuItem::new(label, move |window, cx| {
            let said = hub.update(cx, |it, cx| it.mark(on, &name, &collection, cx));
            let workspace = window.root::<Workspace>().flatten();
            let Some((words, workspace)) = said.zip(workspace) else { return };
            let corner = Corner { title: "API Client".into(), words: words.into(), open: None };
            workspace.update(cx, |it, cx| {
                it.show_corner(corner, |_, _, _| (), window, cx);
            });
        }))
    };
    [overterm_window::Entry::Line].into_iter().chain(items.into_iter().map(item)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_the_persons_and_kept_beside_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("api-environments.json");
        let mut marks = Marks::new(file.clone());
        assert!(!marks.is_marked("Production", "Shop"), "a name says nothing");
        marks.set(true, "Live", "Shop").unwrap();
        assert!(marks.is_marked("Live", "Shop"));
        assert!(!marks.is_marked("Live", "Other"));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "{\n  \"production\" : [\n    \"Shop\\u0000Live\"\n  ]\n}"
        );
        assert!(Marks::new(file.clone()).is_marked("Live", "Shop"), "read again");
        marks.set(false, "Live", "Shop").unwrap();
        assert!(!Marks::new(file).is_marked("Live", "Shop"));
        assert!(reads("get") && reads("OPTIONS") && !reads("POST"));
    }

    #[test]
    fn a_file_that_cant_be_read_marks_everything_and_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("api-environments.json");
        for broken in ["{\n  \"production\" : [\n    \"Shop", "", "{}", "{\"production\": [1]}"] {
            std::fs::write(&file, broken).unwrap();
            let mut marks = Marks::new(file.clone());
            assert!(!marks.is_read() && marks.is_marked("Local", "Shop"), "{broken}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), broken, "only looked at");
            let aside = marks.set(true, "Live", "Shop").unwrap().unwrap();
            assert_eq!(std::fs::read_to_string(aside).unwrap(), broken);
            assert!(marks.is_read() && marks.is_marked("Live", "Shop"));
            assert!(!marks.is_marked("Local", "Shop"));
            assert!(marks.set(true, "Other", "Shop").unwrap().is_none(), "once");
        }
        // Mended meanwhile.
        std::fs::write(&file, "{").unwrap();
        let mut marks = Marks::new(file.clone());
        assert!(!marks.is_read());
        std::fs::write(&file, "{\"production\": []}").unwrap();
        assert!(marks.is_read() && !marks.is_marked("Live", "Shop"));
    }
}
