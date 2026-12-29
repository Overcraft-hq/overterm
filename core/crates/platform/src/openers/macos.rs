//! Launch Services, by its own functions. Apple says to use AppKit's `NSWorkspace` for
//! them, which is the same underneath: but every program of ours that reads a file has
//! this crate in it, and would load AppKit at its start.

#![allow(unsafe_code, reason = "Launch Services is a C interface")]

use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::null_mut;

use objc2_core_foundation::{CFArray, CFRetained, CFString, CFURL};
use objc2_core_services::LSRolesMask;
use objc2_foundation::{NSBundle, NSFileManager, NSString, NSURL};

use super::{Offered, Opener};

#[allow(deprecated, reason = "in favour of AppKit's")]
mod services {
    use objc2_core_services as services;

    use super::*;

    /// Whatever they do with it: show it or edit it.
    const ROLES: LSRolesMask = LSRolesMask::All;

    pub fn default_of(file: &CFURL) -> Option<CFRetained<CFURL>> {
        // SAFETY: it may be told nothing of the error.
        unsafe { services::LSCopyDefaultApplicationURLForURL(file, ROLES, null_mut()) }
    }

    pub fn all_of(file: &CFURL) -> Option<CFRetained<CFArray<CFURL>>> {
        // SAFETY: it takes any URL, and gives an array of URLs.
        unsafe {
            services::LSCopyApplicationURLsForURL(file, ROLES)
                .map(|all| CFRetained::cast_unchecked(all))
        }
    }

    pub fn named(id: &CFString) -> Option<CFRetained<CFArray<CFURL>>> {
        // SAFETY: as the one above.
        unsafe {
            services::LSCopyApplicationURLsForBundleIdentifier(id, null_mut())
                .map(|all| CFRetained::cast_unchecked(all))
        }
    }
}

pub(super) fn of(file: &Path, editors: &[&str]) -> (Vec<Opener>, Offered) {
    let editors = editors.iter().filter_map(|id| named(id)).collect();
    let Some(url) = CFURL::from_file_path(file) else { return (editors, Offered::default()) };
    let all = services::all_of(&url);
    let all = all.iter().flat_map(|all| all.iter()).filter_map(|it| at(&it.to_file_path()?));
    let default = services::default_of(&url).and_then(|it| at(&it.to_file_path()?));
    (editors, Offered { all: all.collect(), default: default.map(|it| it.id) })
}

/// Of several copies the one that the system would take.
pub(super) fn named(id: &str) -> Option<Opener> {
    let all = services::named(&CFString::from_str(id))?;
    at(&all.iter().next()?.to_file_path()?)
}

/// None for what is no app, or has nothing to remember it by.
pub(super) fn at(place: &Path) -> Option<Opener> {
    let url = NSURL::from_directory_path(place)?;
    let id = NSBundle::bundleWithURL(&url)?.bundleIdentifier()?.to_string();
    let path = NSString::from_str(place.to_str()?);
    // As the Finder has it: "Visual Studio Code", whose bundle says "Code".
    let name = NSFileManager::defaultManager().displayNameAtPath(&path).to_string();
    let name = name.strip_suffix(".app").unwrap_or(&name).to_owned();
    Some(Opener { id, name, place: place.to_owned() })
}

pub(super) fn open(file: &Path, with: &Opener) -> Result<(), String> {
    // It says itself why it couldn't, and ends once the app has the file.
    let ended = Command::new("/usr/bin/open")
        .arg("-a")
        .arg(&with.place)
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    match ended.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&ended.stderr).trim().to_owned()),
    }
}

pub(super) fn reveal(file: &Path) -> Result<(), String> {
    let ended = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    match ended.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&ended.stderr).trim().to_owned()),
    }
}

pub(super) fn ask(_: &Path) -> Result<(), String> {
    Err("macOS has no such question".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only looked for: nothing is started.
    #[test]
    fn what_opens_a_text_here() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.txt");
        std::fs::write(&file, "a").unwrap();
        let text_edit = named("com.apple.TextEdit").expect("every Mac has it");
        assert_eq!(text_edit.name, "TextEdit");
        assert_eq!(at(&text_edit.place), Some(text_edit.clone()));
        let (editors, offered) = of(&file, &["com.apple.TextEdit", "nobody.has.this"]);
        assert_eq!(editors, [text_edit]);
        assert!(offered.all.iter().any(|it| it.id == "com.apple.TextEdit"), "{offered:?}");
        let default = offered.default.expect("a text has one");
        assert!(offered.all.iter().any(|it| it.id == default));
        assert_eq!(at(folder.path()), None);
        assert_eq!(at(Path::new("/no/such.app")), None);
    }

    #[test]
    fn it_says_why_it_cannot() {
        let folder = tempfile::tempdir().unwrap();
        let gone = folder.path().join("Gone.app");
        let gone = Opener { id: "x".into(), name: "Gone".into(), place: gone };
        let why = open(&folder.path().join("a.txt"), &gone).unwrap_err();
        assert!(!why.is_empty());
    }
}
