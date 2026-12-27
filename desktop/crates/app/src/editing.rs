//! What every file is opened with.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Entity};
use overterm_editor::{Files, Options, Others, Servers, Serving, VimMemory};
use overterm_terminal::Launch;

use crate::agents::Agents;
use crate::checkouts::Checkouts;
use crate::config::Configuration;
#[cfg(target_os = "macos")]
use crate::glance::Glance;
use crate::kept::Kept;
use crate::notices::Told;
use crate::panes::Panes;
use crate::session::Keeper;

/// The file the program was started with.
pub fn asked() -> Option<PathBuf> {
    named(std::env::args_os().nth(1)?)
}

fn named(file: OsString) -> Option<PathBuf> {
    // An option, or the system's own word to a program it starts.
    if file.to_string_lossy().starts_with('-') {
        return None;
    }
    // As the person means it, wherever the program goes later.
    std::path::absolute(file).ok()
}

/// The app's part in every window: what its terminals and files are made with.
#[derive(Clone)]
pub struct Editing {
    pub launch: Launch,
    pub configuration: Entity<Configuration>,
    /// Vim's memory, the servers, the checkouts' files and where the person
    /// was, all in it, are the same for all of them.
    pub options: Options,
    /// None: no tab says its branch.
    pub checkouts: Option<Checkouts>,
    pub kept: Kept,
    pub session: Entity<Keeper>,
    pub panes: Entity<Panes>,
    pub told: Entity<Told>,
    pub agents: Entity<Agents>,
    #[cfg(target_os = "macos")]
    pub glance: Entity<Glance>,
}

impl Editing {
    pub fn new(
        launch: Launch,
        configuration: Entity<Configuration>,
        servers: &Arc<Servers>,
        cx: &mut App,
    ) -> Self {
        let asked = std::env::var("OVERTERM_EDITOR").unwrap_or_default();
        let environment = launch.platform.environment();
        let checkouts = Checkouts::new(&launch.platform, &launch.processes, environment.clone());
        let files = Files::new(&launch.platform, &launch.processes, environment);
        let shares_selection = !launch.platform.is_isolated();
        let options = Options { files: Some(files), shares_selection, ..options(&asked, servers) };
        let kept = Kept::open(&launch.platform);
        let session = Keeper::open(&launch.platform, cx);
        let panes = Panes::new(&launch.platform, cx);
        #[cfg(target_os = "macos")]
        let glance = Glance::new(&launch.platform, &panes.read(cx).readings().clone(), cx);
        let told = Told::new(&launch.platform, cx);
        let agents = Agents::new(&launch.platform, cx);
        let checkouts = Some(checkouts);
        Self {
            launch,
            configuration,
            options,
            checkouts,
            kept,
            session,
            panes,
            told,
            agents,
            #[cfg(target_os = "macos")]
            glance,
        }
    }

    /// Nothing of the person's, and no server but one a test sets.
    #[cfg(test)]
    pub fn isolated(cx: &mut App) -> Self {
        let launch = crate::isolated();
        let configuration = Configuration::open(&launch.platform, cx);
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Servers::new(&launch.platform, launch.processes.clone(), nothing);
        let kept = Kept::open(&launch.platform);
        let session = Keeper::open(&launch.platform, cx);
        let panes = Panes::new(&launch.platform, cx);
        let options = options("", &Arc::new(servers));
        #[cfg(target_os = "macos")]
        let glance = Glance::new(&launch.platform, &panes.read(cx).readings().clone(), cx);
        let told = Told::new(&launch.platform, cx);
        let agents = Agents::new(&launch.platform, cx);
        Self {
            launch,
            configuration,
            options,
            checkouts: None,
            kept,
            session,
            panes,
            told,
            agents,
            #[cfg(target_os = "macos")]
            glance,
        }
    }
}

/// The settings as `asked` has them, by their names in settings.json without
/// the `editor.`, until they are read from there: `vimMode` is on,
/// `languageServers=false` is off, and what isn't named is as it is by default.
fn options(asked: &str, servers: &Arc<Servers>) -> Options {
    let is_on = |name: &str, by_default: bool| {
        let said = |word: &str| match word.split_once('=') {
            Some((one, value)) => (one == name).then_some(value != "false"),
            None => (word == name).then_some(true),
        };
        asked.split_whitespace().rev().find_map(said).unwrap_or(by_default)
    };
    Options {
        vim: is_on("vimMode", false).then(VimMemory::default),
        breadcrumb: true,
        relative_line_numbers: is_on("relativeLineNumbers", false),
        servers: is_on("languageServers", true).then(|| Serving::new(servers.clone())),
        completions: is_on("completions", true),
        format_on_save: is_on("formatOnSave", false),
        git_marks: is_on("gitGutter", true),
        others: Others::new(|file, asks, cx| crate::host::is_open_elsewhere(file, asks, cx)),
        ..Options::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_and_an_option_is_none() {
        assert_eq!(named("-psn_0_1".into()), None);
        assert_eq!(named("--version".into()), None);
        assert_eq!(named("".into()), None);
        let here = std::env::current_dir().unwrap();
        assert_eq!(named("a file.rs".into()), Some(here.join("a file.rs")));
        let whole = here.join("b.rs");
        assert_eq!(named(whole.clone().into()), Some(whole));
    }

    #[test]
    fn settings_by_their_names() {
        let Launch { platform, processes, .. } = crate::isolated();
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Arc::new(Servers::new(&platform, processes, nothing));
        let options = |asked: &str| {
            let one = options(asked, &servers);
            let (vim, servers) = (one.vim.is_some(), one.servers.is_some());
            [vim, one.relative_line_numbers, servers, one.completions, one.format_on_save]
        };
        assert_eq!(options(""), [false, false, true, true, false]);
        assert_eq!(options("relativeLineNumbers vimMode"), [true, true, true, true, false]);
        assert_eq!(options("vimMode languageServers=false"), [true, false, false, true, false]);
        let asked = "vimMode vimMode=false languageServers=true completions=false formatOnSave";
        assert_eq!(options(asked), [false, false, true, false, true]);
    }
}
