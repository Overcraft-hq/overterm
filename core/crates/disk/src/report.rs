//! A checkout's size by what it is made of.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::rules::Class;
use crate::text;
use crate::tree::{Folder, Scan};

/// One class of a checkout. State is said with Source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub class: Class,
    pub size: u64,
    /// What its folders free together; `None`: not known.
    pub frees: Option<u64>,
    /// Its largest folders, from the checkout on.
    pub folders: Vec<String>,
}

impl Row {
    pub fn title(&self) -> &'static str {
        match self.class {
            Class::Source => "Source and git",
            Class::NotRecognised => "Other",
            class => class.title(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub size: u64,
    /// What removing all of it frees; `None`: not known.
    pub frees: Option<u64>,
    pub is_partial: bool,
    pub rows: Vec<Row>,
}

/// In the order they are listed.
const SHOWN: [Class; 5] =
    [Class::Build, Class::Dependencies, Class::Cache, Class::Source, Class::NotRecognised];

/// What is known of the folders of a scan beside their sizes.
pub struct Known<'a> {
    pub classes: &'a HashMap<PathBuf, Class>,
    /// Git tracks something in this folder.
    pub tracks: &'a dyn Fn(&Path) -> bool,
    /// Other checkouts inside this one: counted with themselves, not here.
    pub others: &'a HashSet<PathBuf>,
}

#[derive(Default)]
struct Sum {
    size: u64,
    /// For the row: path and size.
    folders: Vec<(PathBuf, u64)>,
    /// For what they free.
    paths: Vec<PathBuf>,
}

struct Sums<'a> {
    known: &'a Known<'a>,
    by_class: HashMap<Class, Sum>,
    others: u64,
}

impl Sums<'_> {
    fn holds_another(&self, path: &Path) -> bool {
        self.known.others.iter().any(|other| other != path && other.starts_with(path))
    }

    /// The other checkouts inside a folder that is one class as a whole.
    fn others_in(&self, folder: &Folder, path: &mut PathBuf) -> u64 {
        let mut size = 0;
        for child in &folder.folders {
            path.push(&child.name);
            if self.known.others.contains(path) {
                size += child.size;
            } else if self.holds_another(path) {
                size += self.others_in(child, path);
            }
            path.pop();
        }
        size
    }

    fn visit(&mut self, folder: &Folder, path: &mut PathBuf, is_root: bool) {
        if !is_root && self.known.others.contains(path) {
            self.others += folder.size;
            return;
        }
        let class = self.known.classes.get(path).copied().filter(|class| *class != Class::Source);
        if let Some(class) = class.filter(|_| !is_root) {
            let mut size = folder.size;
            if self.holds_another(path) {
                let inside = self.others_in(folder, path);
                self.others += inside;
                size = size.saturating_sub(inside);
            }
            if class == Class::State {
                // What a rule knows in it is what the rule says: `.terraform`
                // holds the providers.
                for child in &folder.folders {
                    path.push(&child.name);
                    let class = self.known.classes.get(path);
                    if !self.known.others.contains(path)
                        && class.is_some_and(|class| !matches!(class, Class::State | Class::Source))
                    {
                        size = size.saturating_sub(child.size);
                        self.visit(child, path, false);
                    }
                    path.pop();
                }
            }
            let shown = if class == Class::State { Class::Source } else { class };
            let sum = self.by_class.entry(shown).or_default();
            sum.size += size;
            sum.paths.push(path.clone());
            if shown != Class::Source {
                sum.folders.push((path.clone(), size));
            }
            return;
        }
        let mut rest = folder.size;
        for child in &folder.folders {
            rest = rest.saturating_sub(child.size);
            path.push(&child.name);
            self.visit(child, path, false);
            path.pop();
        }
        let is_source = is_root || (self.known.tracks)(path);
        let class = if is_source { Class::Source } else { Class::NotRecognised };
        let sum = self.by_class.entry(class).or_default();
        sum.size += rest;
        if !is_source && rest > 0 {
            sum.folders.push((path.clone(), rest));
        }
    }
}

impl Report {
    /// The classes laid over a scan: a folder that has one counts whole for
    /// it; the rest is source where Git tracks something, else other.
    pub fn of(scan: &Scan, known: &Known<'_>) -> Self {
        let mut sums = Sums { known, by_class: HashMap::new(), others: 0 };
        sums.visit(&scan.root, &mut scan.path.clone(), true);
        let mut rows = Vec::new();
        for class in SHOWN {
            let Some(mut sum) = sums.by_class.remove(&class).filter(|sum| sum.size > 0) else {
                continue;
            };
            sum.folders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let folders = sum.folders.iter().take(3).map(|(path, _)| relative(path, &scan.path));
            let is_known = scan.is_whole() && class != Class::Source && !sum.paths.is_empty();
            rows.push(Row {
                class,
                size: sum.size,
                frees: is_known.then(|| scan.shared.frees(&sum.paths, sum.size)),
                folders: folders.collect(),
            });
        }
        Self {
            size: scan.root.size.saturating_sub(sums.others),
            // What the checkouts inside share with the rest isn't told apart.
            frees: (scan.is_whole() && sums.others == 0).then(|| scan.root.frees()),
            is_partial: scan.is_partial,
            rows,
        }
    }

    pub fn size_of(&self, class: Class) -> u64 {
        self.rows.iter().find(|row| row.class == class).map_or(0, |row| row.size)
    }

    /// What the question before a removal says: `Frees about 3.9 GB; 3.2 GB of
    /// it build output.`
    pub fn removal(&self) -> String {
        let mut line = if self.is_partial { "Frees at least " } else { "Frees about " }.to_owned();
        line.push_str(&text::size(self.frees.unwrap_or(self.size)));
        let parts: Vec<String> =
            [(Class::Build, "of it build output"), (Class::Dependencies, "dependencies")]
                .into_iter()
                .map(|(class, words)| (self.size_of(class), words))
                .filter(|(size, _)| *size > 0)
                .map(|(size, words)| format!("{} {words}", text::size(size)))
                .collect();
        if !parts.is_empty() {
            line.push_str("; ");
            line.push_str(&parts.join(", "));
        }
        line.push('.');
        line
    }

    /// The same for several checkouts at once. Each says what it frees alone:
    /// what they share with one another counts for none of them.
    pub fn removal_of(reports: &[Self]) -> Option<String> {
        if reports.is_empty() {
            return None;
        }
        let rows = SHOWN.into_iter().map(|class| Row {
            class,
            size: reports.iter().map(|report| report.size_of(class)).sum(),
            frees: None,
            folders: Vec::new(),
        });
        let together = Self {
            size: reports.iter().map(|report| report.size).sum(),
            frees: reports.iter().map(|report| report.frees).sum(),
            is_partial: reports.iter().any(|report| report.is_partial),
            rows: rows.collect(),
        };
        Some(together.removal())
    }
}

/// `path` from `top` on, as it is read.
pub(crate) fn relative(path: &Path, top: &Path) -> String {
    text::shown(&path.strip_prefix(top).unwrap_or(path).to_string_lossy())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::tree::Identity;
    use crate::tree::tests::{folder, scan};

    fn classes(of: &[(&str, Class)]) -> HashMap<PathBuf, Class> {
        of.iter().map(|(path, class)| (PathBuf::from(path), *class)).collect()
    }

    fn report(scan: &Scan, of: &[(&str, Class)], others: &[&str]) -> Report {
        Report::of(
            scan,
            &Known {
                classes: &classes(of),
                tracks: &|path| path.starts_with("/c/src") || path == Path::new("/c/infra"),
                others: &others.iter().map(PathBuf::from).collect(),
            },
        )
    }

    fn shop() -> Scan {
        let terraform = folder(".terraform", 70, vec![folder("providers", 60, vec![])]);
        let folders = vec![
            folder("target", 300, vec![folder("debug", 200, vec![])]),
            folder("node_modules", 200, vec![]),
            folder("src", 100, vec![]),
            folder("infra", 90, vec![terraform]),
            folder("assets", 50, vec![]),
            folder(".git", 40, vec![]),
        ];
        scan("/c", folder("c", 800, folders))
    }

    const CLASSES: [(&str, Class); 5] = [
        ("/c/target", Class::Build),
        ("/c/node_modules", Class::Dependencies),
        ("/c/infra/.terraform", Class::State),
        ("/c/infra/.terraform/providers", Class::Dependencies),
        ("/c/.git", Class::State),
    ];

    #[test]
    fn every_byte_is_of_one_class() {
        let report = report(&shop(), &CLASSES, &[]);
        let sizes: Vec<_> = report.rows.iter().map(|row| (row.title(), row.size)).collect();
        // 20 in the root, 100 src, 20 infra, 10 of .terraform, 40 .git.
        assert_eq!(
            sizes,
            [("Build output", 300), ("Dependencies", 260), ("Source and git", 190), ("Other", 50)]
        );
        assert_eq!(report.rows[1].folders, ["node_modules", "infra/.terraform/providers"]);
        assert_eq!(report.rows.iter().map(|row| row.size).sum::<u64>(), report.size);
        assert_eq!(report.frees, Some(800));
        assert_eq!(report.rows[2].frees, None);
        assert_eq!(
            report.removal(),
            "Frees about 800 bytes; 300 bytes of it build output, 260 bytes dependencies."
        );
    }

    #[test]
    fn a_class_frees_what_its_folders_free_together() {
        let mut scan = shop();
        let (one, two): (Arc<Path>, Arc<Path>) =
            (Path::new("/c/node_modules").into(), Path::new("/store").into());
        scan.shared.link(Identity::new(1, 1), 150, 2, &one);
        scan.shared.link(Identity::new(1, 2), 40, 2, &one);
        scan.shared.link(Identity::new(1, 2), 40, 2, &two);
        crate::shared::annotate(&mut scan);
        let report = report(&scan, &CLASSES, &[]);
        assert_eq!(report.rows[1].frees, Some(260 - 190));
        assert_eq!(report.frees, Some(800 - 190));
        scan.is_partial = true;
        let report = super::tests::report(&scan, &CLASSES, &[]);
        assert_eq!((report.frees, report.rows[0].frees), (None, None));
        assert!(report.removal().starts_with("Frees at least 800 bytes; "));
    }

    #[test]
    fn a_checkout_inside_another_counts_with_itself() {
        let api = folder("api", 400, vec![folder("target", 350, vec![])]);
        let worktrees = folder(".worktrees", 410, vec![api]);
        let nested = folder("x", 30, vec![folder("web", 25, vec![])]);
        let root = folder("c", 500, vec![worktrees, nested]);
        let of = [("/c/.worktrees", Class::Cache)];
        let report = report(&scan("/c", root), &of, &["/c/.worktrees/api", "/c/x/web"]);
        assert_eq!(report.size, 75);
        assert_eq!(report.frees, None);
        let sizes: Vec<_> = report.rows.iter().map(|row| (row.class, row.size)).collect();
        assert_eq!(sizes, [(Class::Cache, 10), (Class::Source, 60), (Class::NotRecognised, 5)]);
    }

    #[test]
    fn several_are_summed_and_one_unknown_makes_all_of_it_unknown() {
        assert_eq!(Report::removal_of(&[]), None);
        let one = report(&shop(), &CLASSES, &[]);
        let mut two = one.clone();
        two.frees = Some(700);
        assert_eq!(
            Report::removal_of(&[one.clone(), two.clone()]).unwrap(),
            "Frees about 2 KB; 600 bytes of it build output, 520 bytes dependencies."
        );
        two.frees = None;
        two.size = 5_000;
        let words = Report::removal_of(&[one, two]).unwrap();
        assert!(words.starts_with("Frees about 6 KB; "), "{words}");
    }
}
