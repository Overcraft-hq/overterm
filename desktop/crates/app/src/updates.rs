//! The app's side of updates (docs/rust.md, Updates): the check — once a day at
//! the start, with `updates.checkDaily`, or asked —, the strip's chip, Settings ▸
//! About's part, and each system's next step through `overterm-platform`. What is
//! decided and said is `overterm-update`'s.
//!
//! - **An isolated run asks nobody** but the stand-in a test hands it
//!   (`OVERTERM_UPDATE_PORT`, a server on 127.0.0.1).
//! - **Nothing is installed without a press**: a release found is said, the
//!   download is a press, and what follows the checked file another.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext as _, Context, Entity, Window};
use overterm_net::{Cancel, Net};
use overterm_onboarding::first_run::Launch;
use overterm_platform::Folder;
use overterm_platform::Platform;
use overterm_platform::process::{Command, Processes};
use overterm_update::cask;
use overterm_update::changelog::{self, WHATS_NEW_FROM_KEY, WHATS_NEW_SEEN_KEY};
use overterm_update::channel::{self, Published};
use overterm_update::fetch::{Client, Failure};
use overterm_update::install::{self, Plan};
use overterm_update::offer::{self, Found, Offer};
use overterm_update::state::{Copy, State, Verb};
use overterm_update::target::{Arch, Kind};
use overterm_update::verify::PublicKey;
use overterm_window::{Notice, Workspace, set_notice};
use serde_json::Value as Json;

use crate::settings::Settings;

/// The setting that lets the check run at the start.
pub const CHECK_DAILY: &str = "updates.checkDaily";
/// What a test hands an isolated run: the port of its stand-in for GitHub.
pub const STAND_IN: &str = "OVERTERM_UPDATE_PORT";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// This build's version: the workspace's.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Where GitHub is asked, if anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    GitHub,
    /// A test's server on 127.0.0.1.
    StandIn(u16),
    /// An isolated run without one.
    Nobody,
}

impl Asks {
    pub fn of(platform: &Platform) -> Asks {
        if !platform.is_isolated() {
            return Asks::GitHub;
        }
        let port = platform.environment().get(STAND_IN).and_then(|it| it.to_str()?.parse().ok());
        port.map_or(Asks::Nobody, Asks::StandIn)
    }
}

/// What this copy is: how it was installed, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub kind: Option<Kind>,
    pub arch: Option<Arch>,
    /// The AppImage it runs from, on Linux.
    pub appimage: Option<PathBuf>,
    pub copy: Copy,
}

impl Installed {
    /// This one's, read once.
    pub fn here(platform: &Platform, key: Option<&PublicKey>) -> Installed {
        let environment = platform.environment();
        let appimage = environment.get("APPIMAGE").filter(|it| !it.is_empty()).map(PathBuf::from);
        let kind = Kind::current(appimage.as_ref().and_then(|it| it.to_str()));
        let is_cask = !platform.is_isolated() && is_cask(platform);
        Installed {
            kind,
            arch: Arch::current(),
            appimage,
            copy: Copy { has_key: key.is_some(), is_cask },
        }
    }
}

/// Whether the running bundle is the one the preview's cask manages.
fn is_cask(platform: &Platform) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let exists = |it: &str| Path::new(it).exists();
    let Some(caskroom) = cask::PREVIEW.caskroom(exists) else { return false };
    let Ok(program) = std::env::current_exe() else { return false };
    let Some(bundle) = program.ancestors().find(|it| it.extension().is_some_and(|it| it == "app"))
    else {
        return false;
    };
    let home = platform.folders().path(Folder::Home).to_string_lossy().into_owned();
    let paths = [Some(bundle.to_owned()), bundle.canonicalize().ok()];
    paths
        .into_iter()
        .flatten()
        .any(|it| cask::PREVIEW.is_cask_app(&it.to_string_lossy(), &caskroom, &home))
}

/// The app's one: where an update is, for every window.
pub struct Updates {
    platform: Platform,
    processes: Processes,
    settings: Entity<Settings>,
    asks: Asks,
    /// Made at the first check: its threads aren't wanted before.
    client: Option<Client>,
    key: Option<PublicKey>,
    installed: Installed,
    state: State,
    cancel: Option<Cancel>,
    /// The installer the person said yes to, started as the app quits.
    at_quit: Option<Plan>,
    /// The preview's own changelog: the bundled one, or a test's.
    changelog: &'static str,
    /// This version, on the launches after an update until its chip is opened
    /// or put away.
    whats_new: Option<String>,
    /// The version run before this one's update, when one is remembered: About
    /// lists every version's entry after it.
    updated_from: Option<String>,
}

/// The preview's changelog, apart from the Swift app's `CHANGELOG.md`: an entry
/// for each version released (docs/rust.md, Releasing the preview).
pub const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
/// The setting that lets the chip say what's new after an update.
pub const WHATS_NEW: &str = "updates.whatsNew";

impl Updates {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        settings: &Entity<Settings>,
        cx: &mut App,
    ) -> Entity<Self> {
        let key = PublicKey::built_in();
        let installed = Installed::here(platform, key.as_ref());
        Self::made(platform, processes, settings, Asks::of(platform), key, installed, cx)
    }

    pub fn made(
        platform: &Platform,
        processes: &Processes,
        settings: &Entity<Settings>,
        asks: Asks,
        key: Option<PublicKey>,
        installed: Installed,
        cx: &mut App,
    ) -> Entity<Self> {
        let updates = cx.new(|_| Self {
            platform: platform.clone(),
            processes: processes.clone(),
            settings: settings.clone(),
            asks,
            client: None,
            key,
            installed,
            state: State::Idle,
            cancel: None,
            at_quit: None,
            changelog: CHANGELOG,
            whats_new: None,
            updated_from: None,
        });
        let quitting = updates.downgrade();
        cx.on_app_quit(move |cx| {
            if let Some(updates) = quitting.upgrade() {
                updates.update(cx, |it, _| it.quits());
            }
            std::future::ready(())
        })
        .detach();
        updates
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn copy(&self) -> Copy {
        self.installed.copy
    }

    /// Once a day at the start, when the settings let it: quiet unless newer.
    pub fn check_if_due(&mut self, cx: &mut Context<Self>) {
        if self.asks == Asks::Nobody || !self.settings.read(cx).is_on(CHECK_DAILY) {
            return;
        }
        let now = seconds(SystemTime::now());
        let last = crate::first::recall(&self.platform, LAST_CHECK).and_then(|it| it.as_u64());
        if last.is_some_and(|last| now.saturating_sub(last) < DAY.as_secs()) {
            return;
        }
        self.check(cx);
    }

    /// Asks for the releases now; not over a download, nor over what it brought.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let state = &self.state;
        if matches!(state, State::Checking | State::Downloading(_))
            || matches!(state, State::Ready { .. } | State::Done { .. })
        {
            return;
        }
        let Some(client) = self.client() else {
            return self.set(State::Failed("An isolated run checks for no update.".into()), cx);
        };
        let now = Json::from(seconds(SystemTime::now()));
        if let Err(error) = crate::first::remember(&self.platform, LAST_CHECK, Some(now)) {
            eprintln!("overterm: when updates were checked couldn't be kept: {error}");
        }
        self.set(State::Checking, cx);
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        cx.spawn(async move |this, cx| {
            let found = client.releases(&cancel).await;
            let _ = this.update(cx, |this, cx| this.found(found, cx));
        })
        .detach();
    }

    fn client(&mut self) -> Option<Client> {
        if self.client.is_none() {
            let net = match Net::new() {
                Ok(net) => net,
                Err(error) => {
                    eprintln!("overterm: no network for the update check: {error}");
                    return None;
                }
            };
            self.client = match self.asks {
                Asks::GitHub => Some(Client::github(net)),
                Asks::StandIn(port) => Some(Client::local(net, port)),
                Asks::Nobody => None,
            };
        }
        self.client.clone()
    }

    fn found(&mut self, found: Result<Vec<Published>, Failure>, cx: &mut Context<Self>) {
        self.cancel = None;
        let state = match found {
            Ok(releases) => match (self.installed.kind, self.installed.arch) {
                (Some(kind), Some(arch)) => match offer::find(&releases, current(), kind, arch) {
                    Found::UpToDate => State::UpToDate,
                    Found::Available(offer) => State::Available(offer),
                    Found::NoFile { release } => State::NoFile(release),
                },
                _ => match channel::newest(&releases, current()) {
                    Some(release) => State::NoFile(release.clone()),
                    None => State::UpToDate,
                },
            },
            Err(Failure::Cancelled) => State::Idle,
            Err(failure) => State::Failed(format!("Updates couldn't be checked: {failure}.")),
        };
        self.set(state, cx);
    }

    /// The offer's file downloaded and checked, on the person's press.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        let State::Available(offer) = &self.state else { return };
        let offer = offer.clone();
        let Some(client) = self.client() else { return };
        let downloads = self.platform.folders().path(Folder::Downloads).to_owned();
        let folder = install::folder(offer.kind, &downloads, self.installed.appimage.as_deref());
        let key = self.key.clone();
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        self.set(State::Downloading(offer.clone()), cx);
        cx.spawn(async move |this, cx| {
            let made = std::fs::create_dir_all(&folder);
            let fetched = match made {
                Ok(()) => offer::fetch(&client, &offer, key.as_ref(), &folder, &cancel).await,
                Err(error) => Err(Failure::Disk(error.to_string())),
            };
            let _ = this.update(cx, |this, cx| this.fetched(offer, fetched, cx));
        })
        .detach();
    }

    fn fetched(&mut self, offer: Offer, fetched: Result<PathBuf, Failure>, cx: &mut Context<Self>) {
        self.cancel = None;
        let state = match fetched {
            Ok(file) => State::Ready { plan: install::plan(offer.kind, &file), offer },
            // Given up: offered again.
            Err(Failure::Cancelled) => State::Available(offer),
            Err(Failure::Check(refusal)) => State::Failed(refusal.said()),
            Err(failure) => State::Failed(format!("The update wasn't downloaded: {failure}.")),
        };
        self.set(state, cx);
    }

    /// A check or a download given up; nothing of it is left.
    pub fn cancel(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
    }

    /// The checked file's next step, on the person's press.
    pub fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Ready { offer, plan } = &self.state else { return };
        let (offer, plan) = (offer.clone(), plan.clone());
        let done = |this: &mut Self, cx: &mut Context<Self>| {
            this.set(State::Done { offer: offer.clone(), plan: plan.clone() }, cx);
        };
        match &plan {
            Plan::OpenDiskImage { file } => match self.open(file, cx) {
                Ok(()) => done(self, cx),
                Err(why) => self.set(State::Failed(why), cx),
            },
            Plan::Restart { file } => {
                let Some(running) = self.installed.appimage.clone() else {
                    let why = "This copy doesn't run from an AppImage any more.".to_owned();
                    return self.set(State::Failed(why), cx);
                };
                match install::replace_appimage(file, &running) {
                    Ok(()) => done(self, cx),
                    Err(error) => {
                        let why = format!("The AppImage couldn't be put in place: {error}.");
                        self.set(State::Failed(why), cx);
                    }
                }
            }
            Plan::Type { command } => {
                let home = self.platform.folders().path(Folder::Home).to_owned();
                type_in_tab(home, command.clone(), window, cx);
                done(self, cx);
            }
            Plan::RunInstaller { .. } => {
                self.at_quit = Some(plan.clone());
                done(self, cx);
            }
        }
    }

    /// The Homebrew cask's upgrade, typed into a tab for the person to run.
    pub fn upgrade(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.installed.copy.is_cask {
            return;
        }
        let home = self.platform.folders().path(Folder::Home).to_owned();
        type_in_tab(home, cask::PREVIEW.upgrade(), window, cx);
    }

    /// The release's page, in the person's browser.
    pub fn page(&self, cx: &mut App) {
        if let Some(page) = self.state.page().filter(|_| !self.platform.is_isolated()) {
            cx.open_url(page);
        }
    }

    /// A button pressed.
    pub fn press(&mut self, verb: Verb, window: &mut Window, cx: &mut Context<Self>) {
        match verb {
            Verb::Check => self.check(cx),
            Verb::Download => self.download(cx),
            Verb::Cancel => self.cancel(),
            Verb::Install => self.install(window, cx),
            Verb::Page => self.page(cx),
            Verb::Upgrade => self.upgrade(window, cx),
        }
    }

    /// The disk image opened by what the system opens it with: Finder mounts it.
    fn open(&self, file: &Path, cx: &mut App) -> Result<(), String> {
        let openers = self.platform.openers();
        let offered = openers.of(file, crate::APP.id);
        let with = offered.default.as_deref().and_then(|it| openers.named(it));
        match with {
            Some(with) => openers.open(file, &with).map_err(|it| it.to_string()),
            None if self.platform.is_isolated() => Err("Nothing opens a disk image here.".into()),
            None => {
                cx.open_with_system(file);
                Ok(())
            }
        }
    }

    /// The installer started, if the person said yes to it: it outlives the app,
    /// and Inno Setup closes what is left of it.
    fn quits(&mut self) {
        let Some(Plan::RunInstaller { program, arguments }) = self.at_quit.take() else { return };
        let command = Command::new(program, self.platform.environment()).args(arguments);
        let started = self.processes.hold_detached(command).and_then(|it| it.release());
        if let Err(error) = started {
            eprintln!("overterm: the update's installer couldn't be started: {error}");
        }
    }

    /// The installer waiting for the app to quit.
    #[cfg(test)]
    pub fn at_quit(&self) -> Option<&Plan> {
        self.at_quit.as_ref()
    }

    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        self.tell(cx);
    }

    fn tell(&self, cx: &mut Context<Self>) {
        set_notice(self.notice(cx), cx);
        cx.notify();
    }

    /// The strip's chip: a newer version, else what's new in this one — kept
    /// for after the other. Pressed: Settings ▸ About.
    fn notice(&self, cx: &Context<Self>) -> Option<Notice> {
        if let Some((words, says)) = self.state.chip() {
            let press = Rc::new(|window: &mut Window, cx: &mut App| {
                overterm_settings_page::open_about(window, cx);
            });
            let (words, says) = (words.into(), says.into());
            return Some(Notice { id: "update", words, says, press, dismiss: None });
        }
        let version = self.whats_new.as_ref()?;
        let this = cx.entity().downgrade();
        let press = Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(this) = this.upgrade() {
                this.update(cx, |it, cx| it.show_whats_new(window, cx));
            }
        });
        let this = cx.entity().downgrade();
        let dismiss = Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |it, cx| it.dismiss_whats_new(cx));
        });
        Some(Notice {
            id: "whats new",
            words: format!("What’s new in {version}").into(),
            says: format!(
                "What’s new in {} {version}: Settings ▸ About",
                overterm_update::state::NAME
            )
            .into(),
            press,
            dismiss: Some(dismiss),
        })
    }

    /// After the window shows, with what the start decided: the chip after an
    /// update, with `updates.whatsNew` on, for a version not seen yet whose
    /// changelog has lines since the one it came from. That one is kept, so a
    /// chip neither opened nor put away is there again at the next start.
    pub fn note_launch(&mut self, launch: &Launch, cx: &mut Context<Self>) {
        let recall = |key| crate::first::recall(&self.platform, key)?.as_str().map(str::to_owned);
        let seen = recall(WHATS_NEW_SEEN_KEY);
        let remembered = recall(WHATS_NEW_FROM_KEY);
        let from = changelog::pending_from(
            launch,
            remembered.as_deref(),
            seen.as_deref(),
            Some(current()),
        );
        if from != remembered {
            let kept = from.clone().map(Json::from);
            if let Err(error) = crate::first::remember(&self.platform, WHATS_NEW_FROM_KEY, kept) {
                eprintln!("overterm: the version updated from couldn't be kept: {error}");
            }
        }
        self.updated_from = from.clone().filter(|it| !it.is_empty());
        let enabled = self.settings.read(cx).is_on(WHATS_NEW);
        let changelog = Some(self.changelog);
        self.whats_new =
            changelog::whats_new(from.as_deref(), seen.as_deref(), changelog, current(), enabled);
        self.tell(cx);
    }

    /// The chip pressed, or Help's What's New: Settings ▸ About at the changes,
    /// and the chip not offered again for this version.
    pub fn show_whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        overterm_settings_page::open_about(window, cx);
        self.dismiss_whats_new(cx);
    }

    /// Put away: not offered again for this version.
    pub fn dismiss_whats_new(&mut self, cx: &mut Context<Self>) {
        let Some(version) = self.whats_new.take() else { return };
        let seen = Some(Json::from(version));
        if let Err(error) = crate::first::remember(&self.platform, WHATS_NEW_SEEN_KEY, seen) {
            eprintln!("overterm: the version whose news was seen couldn't be kept: {error}");
        }
        self.tell(cx);
    }

    /// What About lists under "What's new": every version's entry after the one
    /// run before this start's update, through this one; this one's alone when
    /// none is remembered.
    pub fn changes(&self) -> Vec<changelog::Entry> {
        changelog::entries(self.updated_from.as_deref(), current(), self.changelog)
    }
}

/// The key of when updates were last asked for, in `onboarding.json`.
pub const LAST_CHECK: &str = overterm_onboarding::first_run::LAST_UPDATE_CHECK_KEY;

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |it| it.as_secs())
}

/// A line in a new tab of the window, for the person to run.
fn type_in_tab(home: PathBuf, line: String, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    window.defer(cx, move |window, cx| {
        workspace.update(cx, |it, cx| crate::host::type_in(it, home, line, false, window, cx));
    });
}

/// Settings ▸ About's part: the version, where an update is, its buttons.
pub fn about(updates: &Entity<Updates>, cx: &App) -> overterm_settings_page::AboutPart {
    let it = updates.read(cx);
    let buttons = it.state().buttons(it.copy()).into_iter().map(|button| {
        let (updates, verb) = (updates.clone(), button.verb);
        let press = Rc::new(move |window: &mut Window, cx: &mut App| {
            updates.update(cx, |it, cx| it.press(verb, window, cx));
        });
        overterm_settings_page::AboutButton { words: button.words, press }
    });
    overterm_settings_page::AboutPart {
        version: crate::menu_bar::version(),
        said: it.state().said(current(), it.copy()),
        buttons: buttons.collect(),
        changes: it.changes().into_iter().map(|it| (it.version, it.lines)).collect(),
    }
}
