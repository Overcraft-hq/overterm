//! Where an update is for the app, and what is said of it: Settings ▸ About's
//! line and buttons, the strip's chip (docs/rust.md, Updates). The app holds
//! one [`State`] and does what a [`Verb`] says; nothing here reaches a network,
//! a file or a process.
//!
//! Nothing is installed without the person: a release found is only said, a
//! download is a press, and what follows a checked file — the disk image
//! opened, the AppImage put in place, the `apt` line typed, the installer at
//! quit — is another press.

use std::path::Path;

use crate::channel::Published;
use crate::install::Plan;
use crate::offer::Offer;

/// The name the person knows this app by.
pub const NAME: &str = "Overterm Preview";

/// Where an update is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Not asked yet this run.
    Idle,
    Checking,
    UpToDate,
    /// A newer release with a file for this computer.
    Available(Offer),
    /// A newer release, with no file for this computer: its page.
    NoFile(Published),
    Downloading(Offer),
    /// Downloaded and checked; what follows waits for the person.
    Ready {
        offer: Offer,
        plan: Plan,
    },
    /// What followed was done: said until the app runs the new version.
    Done {
        offer: Offer,
        plan: Plan,
    },
    Failed(String),
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Check,
    Download,
    Cancel,
    /// The checked file's next step, by its plan.
    Install,
    /// The release's page in the browser.
    Page,
    /// A Homebrew install: the cask's upgrade typed into a tab, never run.
    Upgrade,
}

/// What a button is, and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub verb: Verb,
    pub words: &'static str,
}

/// What this copy can do with an update, apart from the release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Copy {
    /// The build carries the key the release's sums are signed with.
    pub has_key: bool,
    /// Installed by the preview's Homebrew cask.
    pub is_cask: bool,
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |it| it.to_string_lossy().into())
}

impl State {
    /// The newer version it is about, when there is one.
    pub fn version(&self) -> Option<&str> {
        match self {
            State::Available(offer)
            | State::Downloading(offer)
            | State::Ready { offer, .. }
            | State::Done { offer, .. } => Some(&offer.release.version),
            State::NoFile(release) => Some(&release.version),
            _ => None,
        }
    }

    /// The release's page, when there is one to send the person to.
    pub fn page(&self) -> Option<&str> {
        match self {
            State::NoFile(release) => release.page.as_deref(),
            _ => self.offer()?.release.page.as_deref(),
        }
    }

    fn offer(&self) -> Option<&Offer> {
        match self {
            State::Available(offer)
            | State::Downloading(offer)
            | State::Ready { offer, .. }
            | State::Done { offer, .. } => Some(offer),
            _ => None,
        }
    }

    /// Settings ▸ About's line under the version.
    pub fn said(&self, current: &str, copy: Copy) -> String {
        match self {
            State::Idle => format!("{NAME} {current}."),
            State::Checking => "Checking for updates…".to_owned(),
            State::UpToDate => format!("{NAME} {current} is the newest."),
            State::Available(offer) => {
                let version = &offer.release.version;
                if copy.is_cask {
                    format!(
                        "{NAME} {version} is available. Homebrew installed this copy, so Homebrew upgrades it."
                    )
                } else if copy.has_key {
                    format!("{NAME} {version} is available.")
                } else {
                    format!(
                        "{NAME} {version} is available. This build can't check an update's signature, so download it from the release page."
                    )
                }
            }
            State::NoFile(release) => format!(
                "{NAME} {} is available, with no file for this computer. Download it from the release page.",
                release.version
            ),
            State::Downloading(offer) => format!("Downloading {}…", offer.asset.name),
            State::Ready { offer, plan } => {
                let checked = "downloaded and checked against the release's signature";
                match plan {
                    Plan::OpenDiskImage { file } => format!("{} is {checked}.", name_of(file)),
                    Plan::Restart { .. } => format!(
                        "{NAME} {} is {checked}. Installing puts it in this AppImage's place.",
                        offer.release.version
                    ),
                    Plan::Type { command } => format!(
                        "{} is {checked}. Installing it needs root: “{command}” is typed into a tab for you to run.",
                        offer.asset.name
                    ),
                    Plan::RunInstaller { .. } => format!(
                        "{} is {checked}. Its installer starts as {NAME} quits.",
                        offer.asset.name
                    ),
                }
            }
            State::Done { offer, plan } => {
                let version = &offer.release.version;
                match plan {
                    Plan::OpenDiskImage { file } => format!(
                        "Opened {}: quit {NAME}, then drag the new one to Applications.",
                        name_of(file)
                    ),
                    Plan::Restart { .. } => {
                        format!("{NAME} {version} is installed: quit and open it again to use it.")
                    }
                    Plan::Type { command } => {
                        format!("Typed “{command}” into a tab: run it there.")
                    }
                    Plan::RunInstaller { .. } => {
                        format!("{NAME} {version} is installed as {NAME} quits.")
                    }
                }
            }
            State::Failed(why) => why.clone(),
        }
    }

    /// Its buttons, the first the one most likely wanted.
    pub fn buttons(&self, copy: Copy) -> Vec<Button> {
        let check = Button { verb: Verb::Check, words: "Check for Updates" };
        let page = Button { verb: Verb::Page, words: "Release Page" };
        let has_page = self.page().is_some();
        let with_page = |mut all: Vec<Button>| {
            if has_page {
                all.push(page.clone());
            }
            all
        };
        match self {
            State::Idle | State::UpToDate | State::Failed(_) => with_page(vec![check.clone()]),
            State::Checking => Vec::new(),
            State::Available(_) if copy.is_cask => {
                with_page(vec![Button { verb: Verb::Upgrade, words: "Upgrade in a Tab" }])
            }
            State::Available(_) if copy.has_key => {
                with_page(vec![Button { verb: Verb::Download, words: "Download" }])
            }
            State::Available(_) | State::NoFile(_) => with_page(Vec::new()),
            State::Downloading(_) => vec![Button { verb: Verb::Cancel, words: "Cancel" }],
            State::Ready { plan, .. } => {
                let words = match plan {
                    Plan::OpenDiskImage { .. } => "Open Disk Image",
                    Plan::Restart { .. } => "Install",
                    Plan::Type { .. } => "Type It in a Tab",
                    Plan::RunInstaller { .. } => "Install When It Quits",
                };
                with_page(vec![Button { verb: Verb::Install, words }])
            }
            State::Done { .. } => with_page(Vec::new()),
        }
    }

    /// The strip's chip, while there is something newer the person hasn't
    /// had yet: its words and what it says under the pointer.
    pub fn chip(&self) -> Option<(String, String)> {
        let version = self.version()?;
        let says = match self {
            State::Done { .. } => format!("{NAME} {version} is installed: quit and open it again"),
            State::Downloading(_) => format!("Downloading {NAME} {version}"),
            _ => format!("{NAME} {version} is available: Settings ▸ About"),
        };
        Some((format!("{NAME} {version}"), says))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::channel::Asset;
    use crate::target::Kind;

    fn offer(page: Option<&str>) -> Offer {
        let asset = Asset {
            name: "overterm_3.0.0~preview.2_amd64.deb".into(),
            url: "https://example.invalid/a".into(),
            size: 3,
            digest: None,
        };
        let release = Published {
            tag: "preview-v3.0.0-preview.2".into(),
            version: "3.0.0-preview.2".into(),
            page: page.map(str::to_owned),
            assets: vec![asset.clone()],
        };
        Offer { release, asset, kind: Kind::Deb }
    }

    fn verbs(state: &State, copy: Copy) -> Vec<Verb> {
        state.buttons(copy).into_iter().map(|it| it.verb).collect()
    }

    #[test]
    fn nothing_is_installed_but_by_a_press() {
        let signed = Copy { has_key: true, is_cask: false };
        let found = State::Available(offer(Some("https://example.invalid/r")));
        assert_eq!(verbs(&found, signed), [Verb::Download, Verb::Page]);
        assert_eq!(
            found.said("3.0.0-preview.1", signed),
            "Overterm Preview 3.0.0-preview.2 is available."
        );
        // Without the key: only the page.
        assert_eq!(verbs(&found, Copy::default()), [Verb::Page]);
        assert!(found.said("3.0.0-preview.1", Copy::default()).contains("can't check"));
        // Homebrew's copy: its upgrade, typed.
        let cask = Copy { has_key: true, is_cask: true };
        assert_eq!(verbs(&found, cask), [Verb::Upgrade, Verb::Page]);
        let plan = Plan::Type { command: "sudo apt install /d/o.deb".into() };
        let ready = State::Ready { offer: offer(None), plan: plan.clone() };
        assert_eq!(verbs(&ready, signed), [Verb::Install]);
        assert_eq!(ready.buttons(signed)[0].words, "Type It in a Tab");
        assert!(ready.said("x", signed).contains("“sudo apt install /d/o.deb” is typed"));
        let done = State::Done { offer: offer(None), plan };
        assert_eq!(verbs(&done, signed), Vec::<Verb>::new());
        assert_eq!(
            done.said("x", signed),
            "Typed “sudo apt install /d/o.deb” into a tab: run it there."
        );
    }

    #[test]
    fn each_plan_said() {
        let signed = Copy { has_key: true, is_cask: false };
        let dmg = Plan::OpenDiskImage { file: PathBuf::from("/d/Overterm-Preview-3-arm64.dmg") };
        let ready = State::Ready { offer: offer(None), plan: dmg.clone() };
        assert_eq!(ready.buttons(signed)[0].words, "Open Disk Image");
        let done = State::Done { offer: offer(None), plan: dmg };
        assert_eq!(
            done.said("x", signed),
            "Opened Overterm-Preview-3-arm64.dmg: quit Overterm Preview, then drag the new one to Applications."
        );
        let setup = Plan::RunInstaller { program: PathBuf::from("s.exe"), arguments: Vec::new() };
        let ready = State::Ready { offer: offer(None), plan: setup };
        assert_eq!(ready.buttons(signed)[0].words, "Install When It Quits");
        let appimage = Plan::Restart { file: PathBuf::from("/a/O.AppImage") };
        let done = State::Done { offer: offer(None), plan: appimage };
        assert!(done.said("x", signed).ends_with("quit and open it again to use it."));
    }

    #[test]
    fn the_chip_and_the_page() {
        assert_eq!(State::UpToDate.chip(), None);
        assert_eq!(State::Checking.chip(), None);
        let found = State::Available(offer(Some("https://example.invalid/r")));
        let (words, says) = found.chip().expect("a chip");
        assert_eq!(words, "Overterm Preview 3.0.0-preview.2");
        assert!(says.ends_with("Settings ▸ About"));
        assert_eq!(found.page(), Some("https://example.invalid/r"));
        let release = offer(None).release;
        let none = State::NoFile(release);
        assert_eq!(verbs(&none, Copy { has_key: true, is_cask: false }), Vec::<Verb>::new());
        assert_eq!(verbs(&State::Failed("no".into()), Copy::default()), [Verb::Check]);
        assert_eq!(
            State::UpToDate.said("3.0.0", Copy::default()),
            "Overterm Preview 3.0.0 is the newest."
        );
    }
}
