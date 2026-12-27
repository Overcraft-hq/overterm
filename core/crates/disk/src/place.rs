//! Where a path really is and whose: what is asked of one folder before it may
//! go anywhere.
//!
//! A checkout is known by what its folder is, not by how its path is written:
//! through a link, or in other capitals on a disk that takes them for the same,
//! it is still that checkout.

use std::path::{Path, PathBuf};

use crate::classify::is_plain;
use crate::system::{Files, Kind, Look};
use crate::tree::Identity;

/// So many folders above one are looked at.
const MOST_ABOVE: usize = 64;

/// A folder above another, by its real path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Above {
    pub path: PathBuf,
    pub identity: Option<Identity>,
    /// A repository's top, known to us or not.
    pub has_git: bool,
}

/// What is at a path now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// `None`: nothing is.
    pub look: Option<Look>,
    /// Another disk begins here.
    pub is_mount: bool,
    /// It is a repository's top.
    pub has_git: bool,
    /// The Finder shows it as one thing: an app, a library of photos.
    pub is_package: bool,
    /// The folder that it is in, every link on the way resolved. `None`: it
    /// couldn't be, so that where this is isn't known.
    pub folder: Option<PathBuf>,
    /// The folders above it, the nearest first, up to the home folder and never
    /// that one.
    pub above: Vec<Above>,
}

impl Facts {
    /// Reads them now. Nothing is opened but folders' names.
    pub fn read(files: &dyn Files, path: &Path, home: &Path) -> Self {
        let Ok(look) = files.look(path) else { return Self::default() };
        let is_folder = look.kind == Kind::Folder;
        let folder = path.parent().filter(|_| is_plain(path));
        let folder = folder.and_then(|folder| files.real(folder).ok());
        let volume = |folder: &PathBuf| Some(files.look(folder).ok()?.identity.volume);
        let is_other =
            folder.as_ref().and_then(volume).is_some_and(|it| it != look.identity.volume);
        let real_home = files.real(home).unwrap_or_else(|_| home.to_owned());
        let is_home = |folder: &Path| folder == home || folder == real_home;
        let above = folder.iter().flat_map(|folder| above(files, folder));
        Self {
            look: Some(look),
            is_mount: is_other || files.is_mount(path),
            has_git: is_folder && has_git(files, path),
            is_package: is_folder && files.is_package(path),
            above: above.take_while(|folder| !is_home(&folder.path)).collect(),
            folder,
        }
    }

    pub fn identity(&self) -> Option<Identity> {
        self.look.map(|look| look.identity)
    }

    pub fn is_folder(&self) -> bool {
        self.look.is_some_and(|look| look.kind == Kind::Folder)
    }
}

fn has_git(files: &dyn Files, folder: &Path) -> bool {
    files.look(&folder.join(".git")).is_ok()
}

/// `folder`, a real path, and those above it, but for the disk's root.
fn above(files: &dyn Files, folder: &Path) -> impl Iterator<Item = Above> {
    let folders = folder.ancestors().take(MOST_ABOVE).filter(|folder| folder.parent().is_some());
    folders.map(|folder| Above {
        path: folder.to_owned(),
        identity: files.look(folder).ok().map(|look| look.identity),
        has_git: has_git(files, folder),
    })
}

/// What a path leads to, then the folders above that; `None` where one of them
/// can't be told.
fn chain(files: &dyn Files, path: &Path) -> Option<Vec<Identity>> {
    let real = files.real(path).ok()?;
    let folders = real.ancestors().take(MOST_ABOVE).filter(|folder| folder.parent().is_some());
    folders.map(|folder| files.look(folder).ok().map(|look| look.identity)).collect()
}

/// The checkouts that the app knows: its tabs' and their repositories'.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub home: PathBuf,
    /// Each with what it is and what the folders above it are; nothing where
    /// that couldn't be read.
    checkouts: Vec<(PathBuf, Vec<Identity>)>,
}

/// Where something is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// In a checkout that the app knows, by the path it knows it by.
    Checkout(PathBuf),
    /// In a repository that it doesn't.
    Repository(PathBuf),
    Outside,
}

impl Place {
    pub fn checkout(&self) -> Option<&Path> {
        match self {
            Self::Checkout(path) => Some(path),
            Self::Repository(_) | Self::Outside => None,
        }
    }
}

impl Known {
    pub fn new(
        files: &dyn Files,
        home: &Path,
        checkouts: impl IntoIterator<Item = PathBuf>,
    ) -> Self {
        let checkouts = checkouts.into_iter().map(|path| {
            let chain = chain(files, &path).unwrap_or_default();
            (path, chain)
        });
        Self { home: home.to_owned(), checkouts: checkouts.collect() }
    }

    /// The checkout that this is, by its path or by what it is.
    pub(crate) fn itself(&self, path: &Path, identity: Option<Identity>) -> Option<&Path> {
        let is_it = |(checkout, chain): &&(PathBuf, Vec<Identity>)| {
            checkout == path || identity.is_some() && chain.first().copied() == identity
        };
        self.checkouts.iter().find(is_it).map(|(path, _)| path.as_path())
    }

    /// A checkout that lies somewhere in it.
    pub(crate) fn inside(&self, path: &Path, identity: Option<Identity>) -> Option<&Path> {
        let holds = |(checkout, chain): &&(PathBuf, Vec<Identity>)| {
            let above = chain.get(1..).unwrap_or_default();
            checkout.starts_with(path) || identity.is_some_and(|it| above.contains(&it))
        };
        self.checkouts.iter().find(holds).map(|(path, _)| path.as_path())
    }

    /// The nearest checkout or repository that something is in, never itself.
    pub fn place(&self, path: &Path, facts: &Facts) -> Place {
        for folder in &facts.above {
            if let Some(checkout) = self.itself(&folder.path, folder.identity) {
                return Place::Checkout(checkout.to_owned());
            }
            if folder.has_git {
                return Place::Repository(folder.path.clone());
            }
        }
        // The home folder itself may be one, or what is above it.
        let holds = |(checkout, _): &&(PathBuf, _)| path != checkout && path.starts_with(checkout);
        let nearest = self.checkouts.iter().filter(holds);
        nearest
            .max_by_key(|(checkout, _)| checkout.components().count())
            .map_or(Place::Outside, |(checkout, _)| Place::Checkout(checkout.clone()))
    }
}

/// Whether what a container mounts from `source` has to do with `folder`: it is
/// it, holds it or lies in it. What can't be told counts as yes.
pub fn reaches(files: &dyn Files, source: &Path, folder: &Path) -> bool {
    // As Docker Desktop writes the computer's own paths.
    let source = match source.strip_prefix("/host_mnt") {
        Ok(rest) => Path::new("/").join(rest),
        Err(_) => source.to_owned(),
    };
    let (Some(source), Some(folder)) = (chain(files, &source), chain(files, folder)) else {
        return true;
    };
    match (source.first(), folder.first()) {
        (Some(own), Some(theirs)) => folder.contains(own) || source.contains(theirs),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::Disk;

    fn disk() -> Disk {
        let disk = Disk::default();
        disk.file("/h/code/shop/.git/HEAD", 1).file("/h/code/shop/web/dist/a.js", 1);
        disk.file("/h/code/other/.git", 1).file("/h/code/other/build/a.o", 1);
        disk.file("/h/work/big/a.bin", 1);
        disk
    }

    fn place(disk: &Disk, checkouts: &[&str], path: &str) -> Place {
        let home = Path::new("/h");
        let known = Known::new(disk, home, checkouts.iter().map(PathBuf::from));
        known.place(Path::new(path), &Facts::read(disk, Path::new(path), home))
    }

    #[test]
    fn the_nearest_checkout_or_repository_is_where_it_is() {
        let disk = disk();
        let shop = || Place::Checkout("/h/code/shop".into());
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/shop/web/dist"), shop());
        let other = Place::Repository("/h/code/other".into());
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/other/build"), other);
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/work/big"), Place::Outside);
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/shop"), Place::Outside);
        assert_eq!(place(&disk, &["/h"], "/h/work/big"), Place::Checkout("/h".into()));
    }

    #[test]
    fn a_checkout_is_known_by_what_it_is() {
        let disk = disk();
        let known = Known::new(&disk, Path::new("/h"), ["/h/code/shop".into()]);
        let what = |path: &str| Some(disk.look(Path::new(path)).unwrap().identity);
        let shop = Some(Path::new("/h/code/shop"));
        assert_eq!(known.itself(Path::new("/link"), what("/h/code/shop")), shop);
        assert_eq!(known.inside(Path::new("/link"), what("/h/code")), shop);
        assert_eq!(known.inside(Path::new("/link"), what("/h/work")), None);
        assert_eq!(known.itself(Path::new("/link"), None), None);
    }

    #[test]
    fn what_a_container_mounts_reaches_a_folder_either_way_round() {
        let disk = disk();
        let reaches = |source: &str, folder| reaches(&disk, Path::new(source), Path::new(folder));
        assert!(reaches("/h/code/shop", "/h/code/shop/web/dist"));
        assert!(reaches("/h/code/shop/web/dist/a.js", "/h/code/shop/web"));
        assert!(reaches("/host_mnt/h/code/shop", "/h/code/shop/web/dist"));
        assert!(!reaches("/h/work", "/h/code/shop/web/dist"));
        assert!(reaches("/nowhere", "/h/work"), "not known: it may");
    }
}
