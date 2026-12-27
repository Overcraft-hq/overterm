//! A checkout's folders that go together: each once, what they free as one, and
//! the question.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::question::{Left, Question, goes, left_out, move_button, scope};
use crate::reclaim::Item;
use crate::rules::Class;
use crate::shared::Shared;
use crate::system::Os;
use crate::text;

/// A folder as it was listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    pub checkout: Option<PathBuf>,
    /// The folder of the scan that listed it.
    pub scan: PathBuf,
    pub files: Option<u64>,
    /// What it frees alone; `None`: not known.
    pub frees: Option<u64>,
}

/// So many are named one by one.
const NAMED: usize = 20;

/// Without those that lie in another one, or are there twice: they go with it.
pub fn outermost(rows: &[Row]) -> Vec<&Row> {
    let paths: HashSet<&Path> = rows.iter().map(|row| &*row.item.path).collect();
    let mut seen = HashSet::new();
    let mut outermost = Vec::new();
    for row in rows {
        let path = &*row.item.path;
        if !path.ancestors().skip(1).any(|above| paths.contains(above)) && seen.insert(path) {
            outermost.push(row);
        }
    }
    outermost
}

/// `None`: one of them wasn't read whole.
fn size(rows: &[&Row]) -> Option<u64> {
    rows.iter().map(|row| row.item.size.filter(|_| !row.item.is_unread)).sum()
}

/// What they free when they go together: a file with a name in two of them goes
/// with both. Of two scans each says its own part, and what they share counts
/// for neither. `None`: not known.
pub fn frees(rows: &[Row], shared: &HashMap<PathBuf, &Shared>) -> Option<u64> {
    let mut by_scan: HashMap<&Path, Vec<&Row>> = HashMap::new();
    for row in outermost(rows) {
        by_scan.entry(&row.scan).or_default().push(row);
    }
    let of = |(scan, rows): (&Path, Vec<&Row>)| {
        let shared = shared.get(scan).filter(|shared| shared.is_whole())?;
        let paths: Vec<PathBuf> = rows.iter().map(|row| row.item.path.clone()).collect();
        Some(shared.frees(&paths, size(&rows)?))
    };
    by_scan.into_iter().map(of).sum()
}

/// `14 folders in 6 checkouts · 41 GB · frees about 38 GB once the Trash is
/// emptied`.
pub fn totals(rows: &[Row], frees: Option<u64>, os: Os) -> String {
    let rows = outermost(rows);
    let checkouts: HashSet<&PathBuf> =
        rows.iter().filter_map(|row| row.checkout.as_ref()).collect();
    let mut words = text::count(rows.len() as u64, "folder", "folders");
    if !checkouts.is_empty() {
        let count = text::count(checkouts.len() as u64, "checkout", "checkouts");
        words.push_str(&format!(" in {count}"));
    }
    words.push_str(" · ");
    words.push_str(&size(&rows).map_or_else(|| "size not all read".to_owned(), text::size));
    words.push_str(" · ");
    words.push_str(&frees.map_or_else(
        || "what it frees isn’t known".to_owned(),
        |frees| format!("frees about {} once the {} is emptied", text::size(frees), os.trash()),
    ));
    words
}

/// `Build output — it comes back by a build.`
pub(crate) fn comes_back(item: &Item) -> String {
    let class = item.class.unwrap_or(Class::NotRecognised);
    let how = item.comes_back.unwrap_or(class.comes_back());
    match class {
        Class::Dependencies => format!("Dependencies — they come back by {how}."),
        Class::Build => format!("Build output — it comes back by {how}."),
        class => format!("{}.", class.title()),
    }
}

/// One folder: what it is, its size, and why it frees less.
fn single(row: &Row, frees: Option<u64>, os: Os) -> String {
    let mut words = comes_back(&row.item);
    let (known, trash) = (row.item.size, os.trash());
    let size = known.map_or_else(|| "Its size isn’t known".to_owned(), text::size);
    words.push(' ');
    words.push_str(&size);
    let less = known.zip(frees).map(|(size, frees)| (size, size.saturating_sub(frees)));
    match (less, frees) {
        (Some((size, less)), Some(frees)) if less > size / 20 => {
            let (less, frees) = (text::size(less), text::size(frees));
            words.push_str(&format!(
                " here; {less} of it is shared with files outside it, so this frees about {frees} \
                 once the {trash} is emptied."
            ));
        }
        _ => {
            if let Some(files) = row.files {
                words.push_str(&format!(" in {}", text::count(files, "file", "files")));
            }
            match frees {
                Some(frees) => words.push_str(&format!(
                    "; frees about {} once the {trash} is emptied.",
                    text::size(frees)
                )),
                None => words.push_str("; what it frees isn’t known."),
            }
        }
    }
    words
}

/// Before `rows` go to the trash. `frees`: together; `typed`: as
/// [`Policy::typed`](crate::reclaim::Policy::typed) says.
pub fn question(
    rows: &[Row],
    frees: Option<u64>,
    typed: Option<String>,
    left: &[Left],
    (os, home): (Os, &Path),
) -> Question {
    let shown = outermost(rows);
    let trash = os.trash();
    let (title, mut lines) = if let [row] = shown[..] {
        let title = format!("Move “{}” to the {trash}?", row.item.name());
        let path = text::path(&row.item.path, home);
        (title, vec![path, String::new(), single(row, frees, os)])
    } else {
        let line = |row: &&Row| {
            let class = row.item.class.unwrap_or(Class::NotRecognised).title();
            let mut line = format!("{} — {class}", text::path(&row.item.path, home));
            if let Some(checkout) = &row.checkout {
                line.push_str(&format!(" in “{}”", text::name(checkout)));
            }
            let size = row.item.size.map_or_else(|| "size not known".to_owned(), text::size);
            let frees = row.frees.map_or_else(
                || "frees not known".to_owned(),
                |frees| format!("frees about {}", text::size(frees)),
            );
            format!("{line} · {size} · {frees}")
        };
        let mut lines: Vec<String> = shown.iter().take(NAMED).map(line).collect();
        if shown.len() > NAMED {
            lines.push(format!("…and {} more", shown.len() - NAMED));
        }
        lines.push(String::new());
        lines.push(format!("{}.", totals(rows, frees, os)));
        (format!("Move {} folders to the {trash}?", shown.len()), lines)
    };
    lines.push(String::new());
    lines.push(goes(shown.len() == 1, trash));
    if shown.iter().any(|row| row.item.class == Some(Class::Dependencies)) {
        lines.push("Dependencies come back only with the network.".to_owned());
    }
    if !left.is_empty() {
        lines.push(String::new());
        lines.push("Left out:".to_owned());
        lines.append(&mut left_out(left, home));
    }
    let paths: Vec<&Path> = shown.iter().map(|row| &*row.item.path).collect();
    Question {
        title,
        scope: scope(&paths, home),
        detail: lines.join("\n"),
        button: move_button(os),
        typed,
    }
}

/// Before a folder is deleted for good: its name is typed every time.
pub fn delete_question(row: &Row, (os, home): (Os, &Path)) -> Question {
    let item = &row.item;
    let how = item.comes_back.unwrap_or(Class::Build.comes_back());
    let mut size = item.size.map_or_else(|| "Its size isn’t known".to_owned(), text::size);
    if let Some(files) = row.files {
        size.push_str(&format!(" in {}", text::count(files, "file", "files")));
    }
    let frees = row.frees.map_or_else(
        || "what it frees isn’t known".to_owned(),
        |frees| format!("frees about {} at once", text::size(frees)),
    );
    let detail = format!(
        "{}\n\nBuild output — it comes back by {how}. {size}; {frees}.\n\nIt is deleted \
         permanently: it does not go to the {}, and nothing undoes this. Only a build brings it \
         back ({how}).",
        text::path(&item.path, home),
        os.trash()
    );
    Question {
        title: format!("Delete “{}” permanently?", item.name()),
        scope: scope(&[&item.path], home),
        detail,
        button: "Delete Permanently".to_owned(),
        typed: Some(item.name()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jiff::Timestamp;

    use super::*;
    use crate::text::slashed;
    use crate::tree::Identity;

    const HOME: &str = "/h";

    fn row(path: &str, class: Class, size: u64, frees: u64) -> Row {
        let mut item = Item::new(path.into(), Identity::new(1, 1), Timestamp::UNIX_EPOCH);
        (item.class, item.is_ruled, item.size) = (Some(class), true, Some(size));
        Row {
            item,
            checkout: Some("/h/code/shop".into()),
            scan: "/h/code/shop".into(),
            files: Some(81_400),
            frees: Some(frees),
        }
    }

    fn ask(rows: &[Row], frees: Option<u64>) -> Question {
        question(rows, frees, None, &[], (Os::Mac, Path::new(HOME)))
    }

    #[test]
    fn what_they_free_is_the_unions_and_never_the_sum() {
        let mut shared = Shared::default();
        let folder = |path: &str| -> Arc<Path> { Path::new(path).into() };
        shared.link(Identity::new(1, 5), 200, 2, &folder("/h/code/shop/a"));
        shared.link(Identity::new(1, 5), 200, 2, &folder("/h/code/shop/b"));
        let rows = [
            row("/h/code/shop/a", Class::Build, 200, 0),
            row("/h/code/shop/b", Class::Build, 200, 200),
            row("/h/code/shop/a/deep", Class::Build, 100, 0),
            row("/h/code/shop/b", Class::Build, 200, 200),
        ];
        assert_eq!(outermost(&rows).len(), 2);
        let all = HashMap::from([(PathBuf::from("/h/code/shop"), &shared)]);
        assert_eq!(frees(&rows, &all), Some(400));
        assert_eq!(frees(&rows[..1], &all), Some(0));
        assert_eq!(frees(&rows, &HashMap::new()), None, "that scan isn't there any more");
        let mut unread = rows[0].clone();
        unread.item.is_unread = true;
        assert_eq!(frees(&[unread], &all), None);
    }

    #[test]
    fn one_folder_says_what_it_is_and_what_is_shared() {
        let mut one = row("/h/code/shop/dist", Class::Build, 5_000_000_000, 4_900_000_000);
        one.item.comes_back = Some("npm run build");
        let asked = ask(std::slice::from_ref(&one), Some(4_900_000_000));
        assert_eq!(asked.title, "Move “dist” to the Trash?");
        assert_eq!(slashed(&asked.scope), "In ~/code/shop");
        let expected = "~/code/shop/dist\n\nBuild output — it comes back by npm run build. 5 GB in \
                        81,400 files; frees about 4.9 GB once the Trash is emptied.\n\nIt goes to \
                        the Trash — nothing is freed until it is emptied, and it can be put back \
                        until then. Nothing is deleted here.";
        assert_eq!(slashed(&asked.detail), expected);
        let asked = ask(std::slice::from_ref(&one), Some(1_000_000_000));
        let shared = "5 GB here; 4 GB of it is shared with files outside it, so this frees about \
                      1 GB once";
        assert!(asked.detail.contains(shared), "{}", asked.detail);
    }

    #[test]
    fn several_are_listed_with_their_totals() {
        let mut rows = vec![row("/h/code/shop/node_modules", Class::Dependencies, 3_000, 2_000)];
        for number in 0..21 {
            rows.push(row(&format!("/h/code/shop/{number}/dist"), Class::Build, 1_000, 1_000));
        }
        rows[1].checkout = Some("/h/code/api".into());
        let left = [Left::new(Path::new("/h/code/shop/x"), "it runs")];
        let typed = Some("22 folders".to_owned());
        let asked = question(&rows, Some(9_000), typed, &left, (Os::Windows, Path::new(HOME)));
        assert_eq!(asked.title, "Move 22 folders to the Recycle Bin?");
        assert_eq!(asked.typed.as_deref(), Some("22 folders"));
        let detail = slashed(&asked.detail);
        let first = "~/code/shop/node_modules — Dependencies in “shop” · 3 KB · frees about 2 KB\n";
        assert!(detail.starts_with(first), "{detail}");
        assert!(detail.contains(
            "…and 2 more\n\n22 folders in 2 checkouts · 24 KB · frees about 9 KB once the Recycle \
             Bin is emptied.\n\nThey go to the Recycle Bin — "
        ));
        assert!(detail.contains("\nDependencies come back only with the network.\n\nLeft out:\n"));
    }

    #[test]
    fn a_delete_says_that_nothing_undoes_it() {
        let one = row("/h/code/shop/dist", Class::Build, 5_000_000_000, 4_900_000_000);
        let asked = delete_question(&one, (Os::Mac, Path::new(HOME)));
        assert_eq!(asked.typed.as_deref(), Some("dist"));
        for part in [
            "5 GB in 81,400 files; frees about 4.9 GB at once.",
            "it does not go to the Trash, and nothing undoes this. Only a build brings it back",
        ] {
            assert!(asked.detail.contains(part), "{}", asked.detail);
        }
    }
}
