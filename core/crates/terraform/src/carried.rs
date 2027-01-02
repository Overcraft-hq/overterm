//! Whether what an init puts into a folder came with its repository instead. Validate, a
//! plan and terraform-ls start the programs that are there: an init of the person's fetched
//! those, but a repository can carry a `.terraform` of its own, with any program in it, or
//! have an init take them from its own files.

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::chosen::Chosen;
use crate::disk::is_nothing;
use crate::said::escaped;

/// So many places are named.
const NAMED: usize = 3;
/// What an init leaves in a root.
const INIT: &str = ".terraform";
/// From `providers`: its host, namespace, type, version, platform, and the files there.
const DEEPEST: usize = 6;
/// So much is looked at in one root's, and so many links are followed one after another.
const MOST: usize = 20_000;
const LINKS: usize = 16;
/// How the name of a provider's program begins, and of one that is packed.
const PROVIDER: &str = "terraform-provider-";
/// Terraform's own settings are a few lines.
const LONGEST: u64 = 1 << 20;

/// The repository's own, or nobody can say that they aren't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// Each file, with what tells it from another in its place. What a person says yes
    /// to is these.
    pub files: BTreeSet<String>,
    /// There is a repository, and git doesn't answer.
    is_unsure: bool,
    /// The folders they are in: `live/.terraform`.
    places: BTreeSet<String>,
    /// Files that terraform has its own settings from, `shop/dev.tfrc`.
    settings: BTreeSet<String>,
    /// Those that may name anything, for all that can be told: a person's own too.
    untold: BTreeSet<String>,
    /// So many of `files` are settings, and no providers.
    of_settings: usize,
}

/// What the person has said yes to, until the app ends: files as they were then, whoever
/// asked. Clones are the same one.
#[derive(Clone, Debug, Default)]
pub struct Agreed(Arc<Mutex<HashSet<String>>>);

impl Agreed {
    /// Whether the person said yes to all of them.
    pub fn has(&self, carried: &Carried) -> bool {
        let agreed = self.files();
        carried.files.iter().all(|it| agreed.contains(it))
    }

    pub fn add(&self, carried: &Carried) {
        self.files().extend(carried.files.iter().cloned());
    }

    fn files(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Carried {
    /// In a question that has said already what they are.
    pub fn said(&self) -> String {
        if self.is_unsure {
            return "and git can’t say whether they are the repository’s own".into();
        }
        let whose = match self.files.len() - self.of_settings {
            1 => "1 file there is the repository’s own".to_owned(),
            count => format!("{count} files there are the repository’s own"),
        };
        format!("in {}, and {whose}", self.named())
    }

    fn named(&self) -> String {
        let named: Vec<&str> = self.places.iter().map(String::as_str).take(NAMED).collect();
        let more = match self.places.len().saturating_sub(NAMED) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{}{more}", named.join(", "))
    }
}

/// A sentence of its own, in a question about something that starts them.
impl fmt::Display for Carried {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        if self.is_unsure {
            let words =
                "Git can’t say whether the providers in .terraform came with the repository";
            return write!(out, "{words}: they may be any program.");
        }
        let files = match self.files.len() - self.of_settings {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        let mut said = Vec::new();
        if !self.places.is_empty() {
            said.push(format!(
                "It may start providers that came with the repository, not from a registry: \
                 {files} in {}. They may be any program.",
                self.named()
            ));
        }
        said.extend(self.settings.iter().map(|settings| {
            format!(
                "Terraform has its own settings from a file of the repository, {settings}: they \
                 can name any program as a provider."
            )
        }));
        said.extend(self.untold.iter().map(|settings| {
            format!(
                "What Terraform’s settings in {settings} name can’t be told: it may be a program \
                 of the repository."
            )
        }));
        out.write_str(&said.join(" "))
    }
}

/// Of a folder alone, which is all that a plan or a validate starts something of, or of a
/// checkout with every folder in it, as terraform-ls does. None: there is nothing to
/// start, or an init here put it there; where there is no repository nobody can have
/// carried it.
///
/// An init takes a provider from the root's own `terraform.d/plugins` too, or from wherever
/// the person's settings say, and leaves a link to it or a copy. So a link is what it leads
/// to, and those places count once there was an init.
///
/// `settings` are the files that terraform has its own settings from, where the run gets
/// them, by a path from `folder` or a full one: mostly the one that a variable names. They
/// can name a program for a provider, and no init is needed.
///
/// `git` answers what is asked of it in a folder, or `None` where it doesn't, or not with
/// all of it. It waits for that. No variable that changes what a path means to git may
/// reach it.
pub fn carried<'a>(
    folder: &Path,
    is_whole: bool,
    settings: impl IntoIterator<Item = &'a Path>,
    git: impl Fn(&Path, &[&str]) -> Option<String>,
) -> Option<Carried> {
    look(folder, if is_whole { For::Whole } else { For::Folder }, settings, git)
}

/// What an init of a folder would take from its repository, for whatever comes after it to
/// start. It is the same files then: a yes to them is one for the plan after it, and the
/// question has to say so.
pub fn before_init<'a>(
    folder: &Path,
    settings: impl IntoIterator<Item = &'a Path>,
    git: impl Fn(&Path, &[&str]) -> Option<String>,
) -> Option<Carried> {
    look(folder, For::Init, settings, git)
}

/// What is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Folder,
    Whole,
    Init,
}

fn look<'a>(
    folder: &Path,
    reason: For,
    settings: impl IntoIterator<Item = &'a Path>,
    git: impl Fn(&Path, &[&str]) -> Option<String>,
) -> Option<Carried> {
    let has_init = reason != For::Folder || is_there(&folder.join(INIT));
    let mut settings = settings.into_iter().peekable();
    if !has_init && settings.peek().is_none() {
        return None;
    }
    // One name for each file, whichever way was gone to it.
    let folder = folder.canonicalize().ok()?;
    // The outermost: a submodule comes with the repository too.
    let top = folder.ancestors().filter(|it| is_there(&it.join(".git"))).last()?;
    let is_init = reason == For::Init;
    let mut looks = Looks { top, git, is_init, found: Carried::default() };
    let all = if has_init { looks.all(&folder, reason == For::Whole) } else { Some(()) };
    let all = all.and_then(|()| settings.try_for_each(|it| looks.settings(&folder, it, has_init)));
    if all.is_none() {
        let files = [format!("{} can't be told", folder.display())].into();
        return Some(Carried { files, is_unsure: true, ..Carried::default() });
    }
    (!looks.found.files.is_empty()).then_some(looks.found)
}

fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// As it is now: somebody may have written over it.
fn now(about: &Metadata) -> impl fmt::Debug {
    (about.len(), about.modified().ok())
}

/// What is in a folder, if it is one. `None`: it can't be read.
fn inside_of(folder: &Path) -> Option<Vec<PathBuf>> {
    match folder.read_dir() {
        Ok(inside) => inside.map(|one| Some(one.ok()?.path())).collect(),
        Err(error) => is_nothing(&error).then(Vec::new),
    }
}

/// `None` from any of it: nobody can say.
struct Looks<'a, Git> {
    top: &'a Path,
    git: Git,
    is_init: bool,
    /// So far.
    found: Carried,
}

impl<Git: Fn(&Path, &[&str]) -> Option<String>> Looks<'_, Git> {
    fn all(&mut self, folder: &Path, is_whole: bool) -> Option<()> {
        // By whatever name the disk takes for the same: some see no difference between
        // capitals, and Windows none in a dot at the end.
        let names: &[&str] = match is_whole {
            true => &[":(icase)*.terraform*", ":(icase)*terraform.d*"],
            false => &[":(icase).terraform*", ":(icase)terraform.d*"],
        };
        for (of_git, path) in self.listed(folder, names)? {
            let Some(inside) = inside(&path) else { continue };
            // Git's separators aren't Windows' own.
            let mut place = PathBuf::from(folder.file_name().unwrap_or_default());
            place.extend(inside.split('/'));
            let own = folder.join(inside);
            if self.is_init || own.parent().is_some_and(|it| is_there(&it.join(INIT))) {
                self.has(&folder.join(&path), &of_git, &place);
            }
        }
        if !is_whole {
            return self.links(folder);
        }
        // Where there is a root in it. Those that git doesn't have aren't looked for.
        let roots = self.listed(folder, &[":(icase)*.tf", ":(icase)*.tf.json"])?;
        let roots =
            roots.iter().filter_map(|(_, path)| folder.join(path).parent().map(Path::to_owned));
        for root in roots.collect::<BTreeSet<_>>() {
            self.links(&root)?;
        }
        Some(())
    }

    /// What the links lead to that an init has left in a root, or takes something by.
    fn links(&mut self, root: &Path) -> Option<()> {
        let init = root.join(INIT);
        let mut folders = Vec::new();
        if self.is_init || is_there(&init) {
            let own = root.join("terraform.d");
            folders = vec![(own.join("plugins"), 1), (own, 0)];
        }
        folders.extend([(init.join("providers"), 1), (init, 0)]);
        self.follow(folders)
    }

    /// The links there are ones to follow, as deep as a provider is from the folder at 1.
    fn follow(&mut self, mut folders: Vec<(PathBuf, usize)>) -> Option<()> {
        let (mut looked, mut led) = (0, BTreeSet::new());
        while let Some((at, depth)) = folders.pop() {
            if at.read_link().is_ok() {
                // Many versions of one lead to one place.
                if at.canonicalize().is_ok_and(|to| led.insert(to)) {
                    self.leads(&at)?;
                }
            } else if (1..=DEEPEST).contains(&depth) {
                let inside = inside_of(&at)?;
                looked += inside.len();
                if looked > MOST {
                    return None;
                }
                folders.extend(inside.into_iter().map(|it| (it, depth + 1)));
            }
        }
        Some(())
    }

    /// What git has of that which is found by this path, link after link. The last of them.
    fn leads(&mut self, path: &Path) -> Option<Option<PathBuf>> {
        let (mut path, mut found) = (path.to_owned(), None);
        for _ in 0..LINKS {
            // By its folder's own name; of `a/..` there is none but that of all of it.
            let folder = path.parent().and_then(|it| it.canonicalize().ok());
            let at = match (folder, path.file_name()) {
                (Some(folder), Some(name)) => folder.join(name),
                _ => match path.canonicalize() {
                    Ok(at) => at,
                    Err(_) => return Some(found),
                },
            };
            if let Some(place) = self.place(&at) {
                // Of the top there is no folder above it that has it.
                let (folder, name) = match (at.parent(), at.file_name()) {
                    (Some(folder), Some(name)) if at != self.top => {
                        (folder, format!(":(literal){}", name.to_string_lossy()))
                    }
                    _ => (&*at, ".".to_owned()),
                };
                for (of_git, path) in self.listed(folder, &[&name])? {
                    self.has(&folder.join(path), &of_git, &place);
                    found = Some(place.clone());
                }
            }
            match at.read_link() {
                Ok(to) => path = at.parent().unwrap_or(&at).join(to),
                Err(_) => return Some(found),
            }
        }
        // A ring leads nowhere, and starts nothing.
        Some(found)
    }

    /// What terraform's settings in a file name, and the file itself, where they are the
    /// repository's.
    fn settings(&mut self, folder: &Path, path: &Path, has_init: bool) -> Option<()> {
        let path = folder.join(path);
        // They have a sentence of their own.
        let (places, count) = (self.found.places.clone(), self.found.files.len());
        let own = self.leads(&path)?;
        self.found.places = places;
        let own = own.map(|it| escaped(&it.to_string_lossy()).into_owned());
        let about = match path.metadata() {
            Ok(about) => Some(about),
            Err(error) if is_nothing(&error) => None,
            Err(_) => return None,
        };
        let mut chosen = Chosen::default();
        if let Some(about) = about {
            // Not a pipe: it would wait for somebody to write.
            let is_one = about.is_file() && about.len() <= LONGEST;
            let text = is_one.then(|| std::fs::read(&path).ok()).flatten();
            let read = text.as_deref().and_then(|it| Chosen::read(str::from_utf8(it).ok()?));
            chosen = read.unwrap_or_else(|| {
                let untold = format!("{} {:?} can't be told", path.display(), now(&about));
                self.found.files.insert(untold);
                let name = || escaped(&path.to_string_lossy()).into_owned();
                self.found.untold.insert(own.clone().unwrap_or_else(name));
                Chosen::default()
            });
        }
        self.found.of_settings += self.found.files.len() - count;
        self.found.settings.extend(own);
        for programs in chosen.overrides {
            self.programs(&folder.join(programs))?;
        }
        for mirror in chosen.mirrors.iter().filter(|_| has_init) {
            self.mirror(&folder.join(mirror))?;
        }
        Some(())
    }

    /// A folder that a provider's program is started in, whatever else is there.
    fn programs(&mut self, folder: &Path) -> Option<()> {
        for one in inside_of(folder)? {
            if one.file_name().is_some_and(|it| is_program(&it.to_string_lossy())) {
                self.leads(&one)?;
            }
        }
        Some(())
    }

    /// What an init can take from a folder of the repository's. One elsewhere is the
    /// person's, but for what its links lead back to.
    fn mirror(&mut self, at: &Path) -> Option<()> {
        let at = match at.canonicalize() {
            Ok(at) if at.is_dir() => at,
            Ok(_) => return Some(()),
            Err(error) => return is_nothing(&error).then_some(()),
        };
        if let Some(place) = self.place(&at) {
            for (of_git, path) in self.listed(&at, &["."])? {
                if is_in_mirror(&path) {
                    self.has(&at.join(path), &of_git, &place);
                }
            }
        }
        self.follow(vec![(at, 1)])
    }

    /// `shop/live`, of what is in the repository.
    fn place(&self, at: &Path) -> Option<PathBuf> {
        let top = Path::new(self.top.file_name().unwrap_or_default());
        let place = at.strip_prefix(self.top).ok()?;
        Some(if place == Path::new("") { top.to_owned() } else { top.join(place) })
    }

    fn has(&mut self, file: &Path, of_git: &str, place: &Path) {
        // One that isn't on the disk starts nothing.
        let Ok(about) = file.symlink_metadata() else { return };
        // As git has it, and as it is now.
        if self.found.files.insert(format!("{} {of_git} {:?}", file.display(), now(&about))) {
            self.found.places.insert(escaped(&place.to_string_lossy()).into_owned());
        }
    }

    /// What git has by these names, each with what git says of it.
    fn listed(&self, folder: &Path, names: &[&str]) -> Option<Vec<(String, String)>> {
        let asks = |how: &[&str]| (self.git)(folder, &[how, &["--"], names].concat());
        let staged = asks(&["ls-files", "--recurse-submodules", "--stage", "-z"]);
        // A git before 2.36 has no `--stage` for submodules.
        let plain = || asks(&["ls-files", "--recurse-submodules", "-z"]);
        staged.map(|it| entries(&it, true)).or_else(|| plain().map(|it| entries(&it, false)))
    }
}

/// What git has of each file, where it says so, and its path.
fn entries(listed: &str, is_staged: bool) -> Vec<(String, String)> {
    let entries = listed.split('\0').filter(|it| !it.is_empty());
    let read = |entry: &str| {
        let (of_git, path) = if is_staged { entry.split_once('\t')? } else { ("", entry) };
        Some((of_git.to_owned(), path.to_owned()))
    };
    entries.filter_map(read).collect()
}

/// By its name, in any capitals: terraform takes a packed one so.
fn is_program(name: &str) -> bool {
    name.to_lowercase().starts_with(PROVIDER)
}

/// Whether it is of a provider, by where it is in a mirror: packed in
/// `host/namespace/type/terraform-provider-….zip`, or `host/namespace/type/1.0.0/platform/…`.
fn is_in_mirror(path: &str) -> bool {
    match path.split('/').collect::<Vec<_>>()[..] {
        [_, _, _, packed] => is_program(packed),
        [_, _, _, version, platform, _, ..] => {
            version.starts_with(|it: char| it.is_ascii_digit()) && platform.contains('_')
        }
        _ => false,
    }
}

/// The part of a path up to its `.terraform`, or to its `terraform.d` where that has
/// plugins: a folder, or a link or another repository in its place.
fn inside(path: &str) -> Option<&str> {
    let is = |part: &str, name: &str| part.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(name);
    let mut end = 0;
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        end += part.len();
        let has_plugins = parts.peek().is_none_or(|it| is(it, "plugins"));
        if is(part, INIT) || (is(part, "terraform.d") && has_plugins) {
            return Some(&path[..end]);
        }
        end += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_that_folder() {
        for (path, place) in [
            (".terraform/providers/registry.terraform.io/x/provider", ".terraform"),
            (".terraform", ".terraform"),
            (".Terraform/a", ".Terraform"),
            (".TERRAFORM./a", ".TERRAFORM."),
            (".terraform /a", ".terraform "),
            ("envs/live/.terraform/a/.terraform/b", "envs/live/.terraform"),
            ("live/terraform.d/plugins/x/provider", "live/terraform.d"),
            ("live/Terraform.D", "live/Terraform.D"),
        ] {
            assert_eq!(inside(path), Some(place));
        }
        let others = [
            ".terraform.lock.hcl",
            ".terraform-version",
            "a/.terraformrc",
            "a/terraform/b",
            "terraform.d/credentials.tfrc.json",
            "",
        ];
        assert_eq!(others.map(inside), [None; 6]);
    }

    #[test]
    fn a_yes_is_for_the_same_files_alone() {
        let of = |files: &[&str]| Carried {
            files: files.iter().map(|it| (*it).to_owned()).collect(),
            ..Carried::default()
        };
        let (agreed, other) = (Agreed::default(), Agreed::default());
        agreed.clone().add(&of(&["a 1", "b 1"]));
        assert!(agreed.has(&of(&["a 1"])) && agreed.has(&of(&["a 1", "b 1"])));
        assert!(!agreed.has(&of(&["a 2"])) && !agreed.has(&of(&["a 1", "c 1"])));
        assert!(!other.has(&of(&["a 1"])));
    }

    #[test]
    fn what_a_mirror_has() {
        for path in [
            "registry.terraform.io/acme/thing/terraform-provider-thing_1.0.0_linux_amd64.zip",
            "registry.terraform.io/acme/thing/TERRAFORM-PROVIDER-thing_1.0.0_linux_amd64.zip",
            "registry.terraform.io/acme/thing/1.0.0/linux_amd64/terraform-provider-thing",
            "registry.terraform.io/acme/thing/1.0.0/linux_amd64/docs/LICENSE",
        ] {
            assert!(is_in_mirror(path), "{path}");
        }
        for path in ["README.md", "a/b/c/d", "a/b/c/d/e_f/g", "a/b/c/1.0.0/e/f", "a/b/c/1.0.0/e_f"]
        {
            assert!(!is_in_mirror(path), "{path}");
        }
    }

    #[test]
    fn as_a_question_has_it() {
        let of = |files: usize, places: &[&str]| Carried {
            files: (0..files).map(|it| it.to_string()).collect(),
            places: places.iter().map(|it| (*it).to_owned()).collect(),
            ..Carried::default()
        };
        let one = of(1, &["live/.terraform"]).said();
        assert_eq!(one, "in live/.terraform, and 1 file there is the repository’s own");
        let many = of(9, &["a", "b", "c", "d", "e"]).said();
        assert_eq!(many, "in a, b, c and 2 more, and 9 files there are the repository’s own");
    }
}
