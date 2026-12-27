//! Which of a release's files this computer takes (docs/rust.md, Updates).
//!
//! The names are the packaging's: `desktop/packaging/linux/package.sh`,
//! `desktop/packaging/windows/package.ps1`, and the release workflow's DMG.

use crate::channel::Asset;

/// The system and processor a file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    Arm64,
    X86_64,
}

impl Arch {
    /// This program's.
    pub fn current() -> Option<Arch> {
        if cfg!(target_arch = "aarch64") {
            Some(Arch::Arm64)
        } else if cfg!(target_arch = "x86_64") {
            Some(Arch::X86_64)
        } else {
            None
        }
    }
}

/// How this copy of the app was installed, which says which file updates it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A Mac's disk image, opened for the person to drag the app to
    /// Applications — as the Swift app's update does.
    Dmg,
    /// Linux's AppImage, put in the running one's place.
    AppImage,
    /// Linux's .deb, installed by the person's own `apt` (it needs root).
    Deb,
    /// Windows' Inno Setup installer, run over the installed app.
    Setup,
}

impl Kind {
    /// This copy's: on Linux an AppImage when it runs from one (AppImage's
    /// runtime sets `APPIMAGE` to the file), else the .deb's.
    pub fn current(appimage: Option<&str>) -> Option<Kind> {
        if cfg!(target_os = "macos") {
            Some(Kind::Dmg)
        } else if cfg!(target_os = "windows") {
            Some(Kind::Setup)
        } else if cfg!(target_os = "linux") {
            Some(if appimage.is_some_and(|it| !it.is_empty()) { Kind::AppImage } else { Kind::Deb })
        } else {
            None
        }
    }

    /// The end of the name of this kind's file for `arch`.
    pub fn suffix(self, arch: Arch) -> &'static str {
        match (self, arch) {
            (Kind::Dmg, Arch::Arm64) => "-arm64.dmg",
            (Kind::Dmg, Arch::X86_64) => "-x86_64.dmg",
            (Kind::AppImage, Arch::Arm64) => "-aarch64.AppImage",
            (Kind::AppImage, Arch::X86_64) => "-x86_64.AppImage",
            (Kind::Deb, Arch::Arm64) => "_arm64.deb",
            (Kind::Deb, Arch::X86_64) => "_amd64.deb",
            (Kind::Setup, Arch::Arm64) => "-arm64-setup.exe",
            (Kind::Setup, Arch::X86_64) => "-x64-setup.exe",
        }
    }

    /// The start of its name.
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Dmg => "Overterm-Preview-",
            Kind::AppImage | Kind::Setup => "Overterm-",
            Kind::Deb => "overterm_",
        }
    }
}

/// The checksums' file every release carries, `sha256sum`'s format.
pub const SUMS: &str = "SHA256SUMS";
/// Its Ed25519 signature: 64 bytes.
pub const SIGNATURE: &str = "SHA256SUMS.sig";

/// The one file of `assets` for `kind` and `arch`; none when there is none,
/// or more than one (the release is then nobody's to guess at).
pub fn pick(assets: &[Asset], kind: Kind, arch: Arch) -> Option<&Asset> {
    let mut found = assets.iter().filter(|it| {
        it.name.starts_with(kind.prefix())
            && it.name.ends_with(kind.suffix(arch))
            && !it.name.contains(['/', '\\'])
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// The asset named exactly `name`.
pub fn named<'a>(assets: &'a [Asset], name: &str) -> Option<&'a Asset> {
    assets.iter().find(|it| it.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.to_owned(),
            url: format!("https://example.invalid/{name}"),
            size: 1,
            digest: None,
        }
    }

    #[test]
    fn each_system_its_own_file() {
        let v = "3.0.0-preview.1";
        let assets: Vec<Asset> = [
            format!("Overterm-Preview-{v}-arm64.dmg"),
            format!("Overterm-{v}-x86_64.AppImage"),
            "overterm_3.0.0~preview.1_amd64.deb".to_owned(),
            format!("Overterm-{v}-x64-setup.exe"),
            SUMS.to_owned(),
            SIGNATURE.to_owned(),
        ]
        .iter()
        .map(|it| asset(it))
        .collect();
        let name = |kind, arch| pick(&assets, kind, arch).map(|it| it.name.as_str());
        assert_eq!(
            name(Kind::Dmg, Arch::Arm64),
            Some("Overterm-Preview-3.0.0-preview.1-arm64.dmg")
        );
        assert_eq!(name(Kind::Dmg, Arch::X86_64), None);
        assert_eq!(
            name(Kind::AppImage, Arch::X86_64),
            Some("Overterm-3.0.0-preview.1-x86_64.AppImage")
        );
        assert_eq!(name(Kind::AppImage, Arch::Arm64), None);
        assert_eq!(name(Kind::Deb, Arch::X86_64), Some("overterm_3.0.0~preview.1_amd64.deb"));
        assert_eq!(name(Kind::Setup, Arch::X86_64), Some("Overterm-3.0.0-preview.1-x64-setup.exe"));
        assert_eq!(named(&assets, SUMS).map(|it| &*it.name), Some(SUMS));

        let two = [asset("Overterm-1-x64-setup.exe"), asset("Overterm-2-x64-setup.exe")];
        assert_eq!(pick(&two, Kind::Setup, Arch::X86_64), None, "two: neither is guessed");
        assert_eq!(
            pick(&[asset("Overterm-1.dmg")], Kind::Dmg, Arch::Arm64),
            None,
            "the Swift app's DMG"
        );
    }

    #[test]
    fn linux_by_how_it_runs() {
        if cfg!(target_os = "linux") {
            assert_eq!(Kind::current(Some("/home/p/Overterm.AppImage")), Some(Kind::AppImage));
            assert_eq!(Kind::current(Some("")), Some(Kind::Deb));
            assert_eq!(Kind::current(None), Some(Kind::Deb));
        }
    }
}
