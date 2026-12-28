//! Which environments are production (Swift's `APIEnvironmentMarks` and
//! `APIEnvironmentClass`): only those the person marked, never one whose name
//! says it; kept in Overterm's own folder (`api-environments.json`, Swift's
//! file), never in the collection. By the collection's name and the
//! environment's, so a mark holds in every worktree of the checkout.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use overterm_api::import::{Json, parse_json, serialized};

/// The methods that only read: sent to production without a question.
pub const READ_METHODS: [&str; 3] = ["GET", "HEAD", "OPTIONS"];

pub fn reads(method: &str) -> bool {
    READ_METHODS.contains(&method.to_uppercase().as_str())
}

/// How a production environment is named wherever it is asked.
pub fn scope(environment: &str, collection: &str) -> String {
    format!("PRODUCTION · environment “{environment}” · collection “{collection}”")
}

fn key(collection: &str, environment: &str) -> String {
    format!("{collection}\u{0}{environment}")
}

/// The marks, read at the first question and written as they change.
#[derive(Debug)]
pub struct Marks {
    file: PathBuf,
    marked: Option<BTreeSet<String>>,
}

impl Marks {
    pub fn new(file: PathBuf) -> Self {
        Self { file, marked: None }
    }

    fn load(&mut self) -> &mut BTreeSet<String> {
        let file = &self.file;
        self.marked.get_or_insert_with(|| read(file))
    }

    pub fn is_marked(&mut self, environment: &str, collection: &str) -> bool {
        self.load().contains(&key(collection, environment))
    }

    pub fn set(&mut self, on: bool, environment: &str, collection: &str) -> std::io::Result<()> {
        let key = key(collection, environment);
        let all = self.load();
        if all.contains(&key) == on {
            return Ok(());
        }
        if on {
            all.insert(key);
        } else {
            all.remove(&key);
        }
        let text = written(all);
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&self.file, text)
    }
}

fn read(file: &Path) -> BTreeSet<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let Some(json) = parse_json(&text) else { return BTreeSet::new() };
    let list = json.get("production").and_then(Json::strings).unwrap_or_default();
    list.into_iter().map(str::to_owned).collect()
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
        Some(name) if hub.is_marked(&name, collection) => format!("{name} · Production"),
        Some(name) => name,
        None => "No Environment".into(),
    }
}

/// The environment menu's mark: the environment picked marked production,
/// or the mark taken off.
pub fn mark_entries(
    hub: &gpui::Entity<crate::hub::Apis>,
    collection: &overterm_api::collection::Collection,
    cx: &gpui::App,
) -> Vec<overterm_window::Entry> {
    let Some(name) = hub.read(cx).environment(collection) else { return Vec::new() };
    let is_marked = hub.read(cx).is_marked(&name, collection);
    let label = if is_marked {
        format!("“{name}” Isn’t Production")
    } else {
        format!("Mark “{name}” as Production")
    };
    let (hub, collection) = (hub.clone(), collection.clone());
    let item = overterm_window::MenuItem::new(label, move |_, cx| {
        hub.update(cx, |it, cx| it.mark(!is_marked, &name, &collection, cx));
    });
    vec![overterm_window::Entry::Line, overterm_window::Entry::Item(item)]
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
}
