//! What is done with a checked file on each system (docs/rust.md, Updates):
//! decided here, done by the app through `overterm-platform`.

use std::io;
use std::path::{Path, PathBuf};

use crate::target::Kind;

/// What the app does once the file is checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// macOS: the disk image opened in Finder; the person quits the app and
    /// drags the new one to Applications, as with the Swift app's update.
    OpenDiskImage { file: PathBuf },
    /// Linux's AppImage: already in the running one's place
    /// ([`replace_appimage`]); the next start is the new version.
    Restart { file: PathBuf },
    /// A command typed into a terminal tab for the person to run, never run:
    /// a .deb's `apt` needs root.
    Type { command: String },
    /// Windows: the installer started, the app quitting for it. Inno Setup
    /// closes what is left of the app, replaces the files, and puts the old
    /// ones back if it fails part way.
    RunInstaller { program: PathBuf, arguments: Vec<String> },
}

/// Inno Setup's switches for an update over an installed app: no pages but
/// its progress, no question, no restart of Windows. The person's choice of
/// "for me" or "for everyone" is kept from the first install.
pub const INSTALLER_ARGUMENTS: [&str; 3] = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];

/// Where a kind's file is downloaded: an AppImage beside the running one, so
/// putting it in its place is one rename on one disk; anything else in the
/// person's Downloads.
pub fn folder(kind: Kind, downloads: &Path, appimage: Option<&Path>) -> PathBuf {
    match (kind, appimage.and_then(Path::parent)) {
        (Kind::AppImage, Some(parent)) if !parent.as_os_str().is_empty() => parent.to_owned(),
        _ => downloads.to_owned(),
    }
}

/// What follows a checked `file` of `kind`.
pub fn plan(kind: Kind, file: &Path) -> Plan {
    match kind {
        Kind::Dmg => Plan::OpenDiskImage { file: file.to_owned() },
        Kind::AppImage => Plan::Restart { file: file.to_owned() },
        Kind::Deb => Plan::Type {
            command: format!(
                "sudo apt install {}",
                overterm_command_line::quote::quoted_path(&file.to_string_lossy())
            ),
        },
        Kind::Setup => Plan::RunInstaller {
            program: file.to_owned(),
            arguments: INSTALLER_ARGUMENTS.iter().map(|it| (*it).to_owned()).collect(),
        },
    }
}

/// The checked AppImage `new` put in `running`'s place: made executable, then
/// renamed over it — one step, so a failure at any point leaves the old one
/// whole and `new` deleted. The running program keeps its file open, so it
/// runs on until it is started again.
pub fn replace_appimage(new: &Path, running: &Path) -> io::Result<()> {
    let result = make_executable(new).and_then(|()| std::fs::rename(new, running));
    if result.is_err() {
        let _ = std::fs::remove_file(new);
    }
    result
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_each_goes() {
        let downloads = Path::new("/home/p/Downloads");
        let appimage = Path::new("/home/p/Apps/Overterm.AppImage");
        assert_eq!(folder(Kind::AppImage, downloads, Some(appimage)), Path::new("/home/p/Apps"));
        assert_eq!(folder(Kind::AppImage, downloads, None), downloads);
        assert_eq!(folder(Kind::Deb, downloads, Some(appimage)), downloads);
        assert_eq!(
            plan(Kind::Deb, Path::new("/home/p/Downloads/overterm_3_amd64.deb")),
            Plan::Type {
                command: "sudo apt install /home/p/Downloads/overterm_3_amd64.deb".into()
            }
        );
        let Plan::Type { command } = plan(Kind::Deb, Path::new("/home/p/My Files/o.deb")) else {
            panic!("a command")
        };
        assert_eq!(command, "sudo apt install '/home/p/My Files/o.deb'");
    }
}
