//! What the person is asked before anything goes: what it is, to the last
//! character, what comes back and how, and what was left out.

use std::path::{Path, PathBuf};

use crate::system::Os;
use crate::text;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Question {
    pub title: String,
    /// `In ~/code/shop`.
    pub scope: String,
    pub detail: String,
    pub button: String,
    /// It has to be typed, to the letter: a folder's name, `12 folders`.
    pub typed: Option<String>,
}

/// Something that didn't go, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: PathBuf,
    pub why: String,
}

impl Left {
    pub fn new(path: &Path, why: impl Into<String>) -> Self {
        Self { path: path.to_owned(), why: why.into() }
    }

    /// `~/code/shop/dist: it changed since it was listed`.
    pub fn said(&self, home: &Path) -> String {
        format!("{}: {}", text::path(&self.path, home), self.why)
    }
}

/// So many are named one by one.
const NAMED: usize = 10;

/// What was left out, the first few of them.
pub fn left_out(left: &[Left], home: &Path) -> Vec<String> {
    let mut lines: Vec<String> = left.iter().take(NAMED).map(|one| one.said(home)).collect();
    if left.len() > NAMED {
        lines.push(format!("…and {} more", left.len() - NAMED));
    }
    lines
}

/// `In ~/code/shop`, or `3 places`.
pub fn scope(paths: &[&Path], home: &Path) -> String {
    let mut folders: Vec<&Path> = paths.iter().filter_map(|path| path.parent()).collect();
    folders.sort_unstable();
    folders.dedup();
    match folders[..] {
        [one] => format!("In {}", text::path(one, home)),
        _ => format!("{} places", folders.len()),
    }
}

/// A tool's own command, or its dry run: it is typed into a new tab in the home
/// folder and waits there for the person's Return.
pub fn typing(
    tool: &str,
    command: &str,
    note: &str,
    is_dry: bool,
    frees: Option<&str>,
) -> Question {
    let mut detail = format!(
        "Typed into a new tab in your home folder, not run — press Return there to run it:\n\n\
         {command}\n\n"
    );
    if is_dry {
        detail.push_str(
            "This is the tool’s dry run: it lists what would go and removes nothing. Clean again \
             types the command itself.",
        );
    } else {
        detail.push_str(&frees.map_or_else(
            || "What the tool itself removes.".to_owned(),
            |frees| format!("It frees {frees} — what the tool itself removes."),
        ));
        if !note.is_empty() {
            detail.push_str(&format!(" Then: {note}."));
        }
    }
    let verb = if is_dry { "Dry run" } else { "Clean" };
    Question {
        title: format!("{verb} “{}”?", text::shown(tool)),
        scope: "~".to_owned(),
        detail,
        button: TYPE.to_owned(),
        typed: None,
    }
}

pub(crate) const TYPE: &str = "Type in a New Tab";

/// `Move to Trash`.
pub fn move_button(os: Os) -> String {
    format!("Move to {}", os.trash())
}

/// Things that no rule knows, or a tool's own folders: every path, what they
/// are, and when the space comes back.
pub fn moving(
    title: String,
    paths: &[&Path],
    size: Option<u64>,
    what: &str,
    left: &[Left],
    (os, home): (Os, &Path),
) -> Question {
    let trash = os.trash();
    let is_one = paths.len() == 1;
    let mut lines: Vec<String> = paths.iter().take(20).map(|path| text::path(path, home)).collect();
    if paths.len() > 20 {
        lines.push(format!("…and {} more", paths.len() - 20));
    }
    let mut detail = lines.join("\n");
    detail.push_str("\n\n");
    if !what.is_empty() {
        detail.push_str(what);
        detail.push_str(if what.ends_with('.') { " " } else { ". " });
    }
    match size {
        Some(size) => {
            let holds = if is_one { "It holds" } else { "Together they hold" };
            detail.push_str(&format!("{holds} {} on disk. ", text::size(size)));
        }
        None => detail.push_str("Not all of it was read, so its size isn’t known. "),
    }
    detail.push_str(&goes(is_one, trash));
    if !left.is_empty() {
        detail.push_str("\n\nLeft out:\n");
        detail.push_str(&left_out(left, home).join("\n"));
    }
    Question { title, scope: scope(paths, home), detail, button: move_button(os), typed: None }
}

pub(crate) fn goes(is_one: bool, trash: &str) -> String {
    let (goes, it) = if is_one { ("It goes", "it") } else { ("They go", "they") };
    format!(
        "{goes} to the {trash} — nothing is freed until it is emptied, and {it} can be put back \
         until then. Nothing is deleted here."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::slashed;

    const HOME: &str = "/h";

    #[test]
    fn a_command_is_shown_as_it_is_typed() {
        let asked =
            typing("Go build cache", "go clean -cache", "builds take longer", false, Some("1 GB"));
        assert_eq!(asked.title, "Clean “Go build cache”?");
        let end = "\n\ngo clean -cache\n\nIt frees 1 GB — what the tool itself removes. Then: \
                   builds take longer.";
        assert!(asked.detail.ends_with(end), "{}", asked.detail);
        let dry = typing("Go", "go clean -n -cache", "x", true, Some("1 GB"));
        assert_eq!(dry.title, "Dry run “Go”?");
        assert!(dry.detail.contains("removes nothing") && !dry.detail.contains("frees"));
    }

    #[test]
    fn every_path_is_named_and_what_was_left_out() {
        let home = Path::new(HOME);
        let paths: Vec<PathBuf> = (0..22).map(|number| home.join(format!("w/{number}"))).collect();
        let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let left: Vec<Left> = (0..12).map(|_| Left::new(&home.join("w/x"), "it runs")).collect();
        let title = "Move 22 folders?".to_owned();
        let asked = moving(title, &paths, Some(5_000_000), "Caches", &left, (Os::Mac, home));
        assert_eq!((&*slashed(&asked.scope), &*asked.button), ("In ~/w", "Move to Trash"));
        assert!(asked.detail.contains("…and 2 more\n\nCaches. Together they hold 5 MB on disk. "));
        assert!(asked.detail.contains("They go to the Trash — nothing is freed until"));
        let detail = slashed(&asked.detail);
        assert!(detail.ends_with("~/w/x: it runs\n…and 2 more"), "{detail}");
        let asked = moving(String::new(), &paths[..1], None, "", &[], (Os::Windows, home));
        assert!(asked.detail.contains("isn’t known. It goes to the Recycle Bin"));
        let two = [Path::new("/h/a/x"), Path::new("/h/b/x")];
        assert_eq!(scope(&two, home), "2 places");
    }
}
