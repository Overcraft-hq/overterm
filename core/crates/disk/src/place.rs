//! Where a path really is and whose: what is asked of one folder before it may
//! go anywhere.
//!
//! A checkout is known by what its folder is, not by how its path is written:
//! through a link, in other capitals on a disk that takes them for the same, or
//! by the short name that Windows gives a long one, it is still that checkout.
//! So is the home folder.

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
    /// What that folder is.
    pub folder_identity: Option<Identity>,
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
        let identity = |path: &Path| files.look(path).ok().map(|look| look.identity);
        let folder_identity = folder.as_deref().and_then(identity);
        let is_other = folder_identity.is_some_and(|it| it.volume != look.identity.volume);
        let real_home = files.real(home).unwrap_or_else(|_| home.to_owned());
        let home_identity = identity(&real_home);
        let is_home = |one: &Above| {
            one.path == home || one.path == real_home || is_one(one.identity, home_identity)
        };
        let above = folder.iter().flat_map(|folder| above(files, folder));
        Self {
            look: Some(look),
            is_mount: is_other || files.is_mount(path),
            has_git: is_folder && has_git(files, path),
            is_package: is_folder && files.is_package(path),
            above: above.take_while(|folder| !is_home(folder)).collect(),
            folder,
            folder_identity,
        }
    }

    /// Where `path`, which these are of, really is.
    pub fn real(&self, path: &Path) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(path.file_name()?))
    }

    pub fn identity(&self) -> Option<Identity> {
        self.look.map(|look| look.identity)
    }

    pub fn is_folder(&self) -> bool {
        self.look.is_some_and(|look| look.kind == Kind::Folder)
    }
}

/// The same thing, as far as both are known.
fn is_one(one: Option<Identity>, other: Option<Identity>) -> bool {
    one.is_some() && one == other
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

/// What a path leads to.
#[derive(Debug, Clone, Default)]
struct End {
    real: PathBuf,
    /// What is there, then the folders above it.
    chain: Vec<Identity>,
}

impl End {
    /// `None` where it, or a folder above it, can't be told.
    fn of(files: &dyn Files, path: &Path) -> Option<Self> {
        let real = files.real(path).ok()?;
        let folders = real.ancestors().take(MOST_ABOVE).filter(|folder| folder.parent().is_some());
        let look = |folder| files.look(folder).ok().map(|look| look.identity);
        let chain = folders.map(look).collect::<Option<_>>()?;
        Some(Self { real, chain })
    }

    fn itself(&self) -> Option<Identity> {
        self.chain.first().copied()
    }
}

/// The checkouts that the app knows: its tabs' and their repositories'.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub home: PathBuf,
    /// `None`, here and of a checkout: it couldn't be read.
    home_end: Option<End>,
    checkouts: Vec<(PathBuf, Option<End>)>,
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
            let end = End::of(files, &path);
            (path, end)
        });
        Self {
            home: home.to_owned(),
            home_end: End::of(files, home),
            checkouts: checkouts.collect(),
        }
    }

    /// The home folder where it really is, as far as that is known.
    pub(crate) fn real_home(&self) -> &Path {
        self.home_end.as_ref().map_or(&self.home, |end| &end.real)
    }

    /// The home folder is this, or lies somewhere in it.
    pub(crate) fn holds_home(&self, path: &Path, facts: &Facts) -> bool {
        let is_above = |end: &End| facts.identity().is_some_and(|it| end.chain.contains(&it));
        self.home.starts_with(path)
            || facts.real(path).is_some_and(|real| self.real_home().starts_with(real))
            || self.home_end.as_ref().is_some_and(is_above)
    }

    /// It lies directly in the home folder.
    pub(crate) fn is_the_homes(&self, path: &Path, facts: &Facts) -> bool {
        path.parent() == Some(&self.home)
            || facts.folder.as_deref() == Some(self.real_home())
            || is_one(facts.folder_identity, self.home_end.as_ref().and_then(End::itself))
    }

    /// The checkout that this is, by its path or by what it is.
    pub(crate) fn itself(&self, path: &Path, identity: Option<Identity>) -> Option<&Path> {
        let by_path = self.checkouts.iter().find(|(checkout, _)| checkout == path);
        let is_it = |(_, end): &&(PathBuf, Option<End>)| {
            is_one(end.as_ref().and_then(End::itself), identity)
        };
        by_path.or_else(|| self.checkouts.iter().find(is_it)).map(|(path, _)| path.as_path())
    }

    /// Whether `checkout`, one of these, is among `others` too, by whichever
    /// path.
    pub(crate) fn is_among(&self, checkout: &Path, others: &Self) -> bool {
        let own = self.checkouts.iter().find(|(path, _)| path == checkout);
        let identity = own.and_then(|(_, end)| end.as_ref()?.itself());
        others.itself(checkout, identity).is_some()
    }

    /// A checkout that lies somewhere in it.
    pub(crate) fn inside(&self, path: &Path, identity: Option<Identity>) -> Option<&Path> {
        let holds = |(checkout, end): &&(PathBuf, Option<End>)| {
            let above = end.as_ref().and_then(|end| end.chain.get(1..)).unwrap_or_default();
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
        let real = facts.real(path);
        let is_in = |path: &Path, checkout: &Path| path != checkout && path.starts_with(checkout);
        let holds = |(checkout, end): &&(PathBuf, Option<End>)| {
            let ends = real.as_ref().zip(end.as_ref());
            is_in(path, checkout) || ends.is_some_and(|(real, end)| is_in(real, &end.real))
        };
        let nearest = self.checkouts.iter().filter(holds);
        nearest
            .max_by_key(|(checkout, _)| checkout.components().count())
            .map_or(Place::Outside, |(checkout, _)| Place::Checkout(checkout.clone()))
    }
}

/// What Docker's engine says that a container mounts, as this computer calls it.
/// On Windows the engine is in a Linux of its own and has the disks at a place
/// there: `C:\\code` may be `/run/desktop/mnt/host/c/code`. `None`: a socket of
/// that Linux, which holds no folder of this computer. Any other path of it
/// stays as it is said: what it leads to isn't known.
pub fn mounted(source: &str, is_windows: bool) -> Option<PathBuf> {
    if !is_windows || !source.starts_with('/') {
        return Some(source.into());
    }
    if source.ends_with(".sock") {
        return None;
    }
    let of_a_disk = |place: &str| {
        let rest = source.strip_prefix(place)?;
        let (disk, rest) = rest.split_once('/').unwrap_or((rest, ""));
        let is_disk = disk.len() == 1 && disk.starts_with(|it: char| it.is_ascii_alphabetic());
        is_disk.then(|| format!("{}:\\{}", disk.to_ascii_uppercase(), rest.replace('/', "\\")))
    };
    let places = ["/run/desktop/mnt/host/", "/host_mnt/", "/mnt/", "/"];
    let found = places.into_iter().find_map(of_a_disk);
    Some(found.map_or_else(|| source.into(), PathBuf::from))
}

/// Whether what a container mounts from `source` has to do with `folder`: it is
/// it, holds it or lies in it. What can't be told counts as yes.
pub fn reaches(files: &dyn Files, source: &Path, folder: &Path) -> bool {
    // As Docker Desktop writes the computer's own paths.
    let source = match source.strip_prefix("/host_mnt") {
        Ok(rest) => Path::new("/").join(rest),
        Err(_) => source.to_owned(),
    };
    let (Some(source), Some(folder)) = (End::of(files, &source), End::of(files, folder)) else {
        return true;
    };
    match (source.itself(), folder.itself()) {
        (Some(own), Some(theirs)) => folder.chain.contains(&own) || source.chain.contains(&theirs),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Disk, at};

    fn disk() -> Disk {
        let disk = Disk::default();
        disk.file("/h/code/shop/.git/HEAD", 1).file("/h/code/shop/web/dist/a.js", 1);
        disk.file("/h/code/other/.git", 1).file("/h/code/other/build/a.o", 1);
        disk.file("/h/work/big/a.bin", 1);
        disk
    }

    fn known(disk: &Disk, checkouts: &[&str]) -> Known {
        Known::new(disk, &at("/h"), checkouts.iter().map(|path| at(path)))
    }

    fn facts(disk: &Disk, path: &str) -> Facts {
        Facts::read(disk, &at(path), &at("/h"))
    }

    fn place(disk: &Disk, checkouts: &[&str], path: &str) -> Place {
        known(disk, checkouts).place(&at(path), &facts(disk, path))
    }

    #[test]
    fn the_nearest_checkout_or_repository_is_where_it_is() {
        let disk = disk();
        let shop = || Place::Checkout(at("/h/code/shop"));
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/shop/web/dist"), shop());
        let other = Place::Repository(at("/h/code/other"));
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/other/build"), other);
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/work/big"), Place::Outside);
        assert_eq!(place(&disk, &["/h/code/shop"], "/h/code/shop"), Place::Outside);
        assert_eq!(place(&disk, &["/h"], "/h/work/big"), Place::Checkout(at("/h")));
    }

    #[test]
    fn it_is_there_by_every_name() {
        let disk = disk();
        disk.way("/SHORT~1", "/h").way("/link", "/h/code/shop");
        for path in ["/h/code/shop/web/dist", "/SHORT~1/code/shop/web/dist", "/link/web/dist"] {
            for checkout in ["/h/code/shop", "/SHORT~1/code/shop", "/link"] {
                let its = Place::Checkout(at(checkout));
                assert_eq!(place(&disk, &[checkout], path), its, "{path} in {checkout}");
            }
            // The home folder is a checkout, and what is in it is in that one.
            disk.remove(&at("/h/code/shop/.git"));
            for home in ["/h", "/SHORT~1"] {
                let its = Place::Checkout(at(home));
                assert_eq!(place(&disk, &[home], path), its, "{path} in {home}");
            }
        }
        // The folders above it end at the home folder, whatever it is called.
        disk.file("/h/.git", 1);
        assert_eq!(place(&disk, &[], "/SHORT~1/work/big"), Place::Outside);
    }

    #[test]
    fn the_home_folder_is_known_by_what_it_is() {
        let disk = disk();
        // As macOS has a second name for what lies on the disk of its data.
        disk.file("/data/users/h/x", 1).way("/SHORT~1", "/h");
        let home = disk.look(&at("/h")).unwrap();
        disk.with("/data/users/h", |node| node.look = home);
        let known = known(&disk, &[]);
        for (path, is_held, is_the_homes) in [
            ("/h", true, false),
            ("/SHORT~1", true, false),
            ("/data/users/h", true, false),
            ("/h/work", false, true),
            ("/SHORT~1/work", false, true),
            ("/data/users/h/x", false, true),
            ("/h/work/big", false, false),
        ] {
            let facts = facts(&disk, path);
            assert_eq!(known.holds_home(&at(path), &facts), is_held, "{path}");
            assert_eq!(known.is_the_homes(&at(path), &facts), is_the_homes, "{path}");
        }
    }

    #[test]
    fn a_checkout_is_known_by_what_it_is() {
        let disk = disk();
        disk.way("/link", "/h/code/shop");
        let shop = known(&disk, &["/h/code/shop"]);
        let what = |path: &str| Some(disk.look(&at(path)).unwrap().identity);
        let its = at("/h/code/shop");
        assert_eq!(shop.itself(&at("/link"), what("/h/code/shop")), Some(&*its));
        assert_eq!(shop.inside(&at("/link"), what("/h/code")), Some(&*its));
        assert_eq!(shop.inside(&at("/link"), what("/h/work")), None);
        assert_eq!(shop.itself(&at("/link"), None), None);
        // Of two names for one the path's own is the first.
        let two = known(&disk, &["/h/code/shop", "/link", "/h/code/other"]);
        assert_eq!(two.itself(&at("/link"), what("/h/code/shop")), Some(&*at("/link")));
        assert!(two.is_among(&at("/link"), &shop) && !two.is_among(&at("/h/code/other"), &shop));
        assert!(!two.is_among(&at("/h/code/shop"), &known(&disk, &["/h/code/gone"])));
    }

    #[test]
    fn what_docker_says_on_windows_is_a_path_of_this_computer() {
        for (said, here) in [
            (r"C:\code\shop", Some(r"C:\code\shop")),
            ("/run/desktop/mnt/host/c/code/shop", Some(r"C:\code\shop")),
            ("/host_mnt/d/code", Some(r"D:\code")),
            ("/mnt/c/code", Some(r"C:\code")),
            ("/c/code", Some(r"C:\code")),
            ("/host_mnt/c", Some(r"C:\")),
            ("/var/run/docker.sock", None),
            // Of a Linux beside it: nobody here knows what it leads to.
            ("/run/desktop/mnt/host/wsl/shop", Some("/run/desktop/mnt/host/wsl/shop")),
            ("/home/me/shop", Some("/home/me/shop")),
        ] {
            assert_eq!(mounted(said, true), here.map(PathBuf::from), "{said}");
        }
        for said in ["/c/code", "/host_mnt/h/code", "/work/app.sock"] {
            assert_eq!(mounted(said, false), Some(said.into()), "{said}");
        }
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
