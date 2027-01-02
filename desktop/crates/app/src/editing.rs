//! What every file is opened with.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Entity};
use overterm_agents_view::Reader;
use overterm_editor::{Files, Opener, Options, Others, Servers, Serving, VimMemory};
use overterm_git::program::Git;
use overterm_info::Logs;
use overterm_kubernetes::{Asker, Clusters};
use overterm_platform::{Folder, Platform};
use overterm_settings::value::Value;
use overterm_terminal::Launch;
use overterm_terraform_view::Terraform;
use overterm_usage_view::Usage;

use crate::agents::{Agents, Given};
use crate::awake::Turns;
use crate::checkouts::Checkouts;
use crate::config::Configuration;
#[cfg(target_os = "macos")]
use crate::glance::Glance;
use crate::kept::Kept;
use crate::notices::Told;
use crate::owners::{Owners, Started};
use crate::panes::Panes;
use crate::records::Records;
use crate::session::Keeper;
use crate::settings::{Changed, Settings};
use crate::tasks::Began;
use crate::terraform::{Terraforms, known};

/// What an earlier run left is asked about so long after the start, once the shells of
/// the windows are there.
const LAUNCHED: Duration = Duration::from_secs(10);

/// The file the program was started with.
pub fn asked() -> Option<Asked> {
    of(std::env::args_os().nth(1)?)
}

fn of(word: OsString) -> Option<Asked> {
    match word.to_str().filter(|it| overterm_incoming::is_one(it)) {
        Some(link) => Some(Asked::Link(link.to_owned())),
        None => named(word).map(Asked::File),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    File(PathBuf),
    /// As Linux and Windows hand one over.
    Link(String),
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
    pub settings: Entity<Settings>,
    /// For the editor.
    pub terraforms: Entity<Terraforms>,
    /// What was planned and applied, in every window.
    pub terraform: Entity<Terraform>,
    pub configuration: Entity<Configuration>,
    /// The servers, the checkouts' files and where the person was, all in it,
    /// are the same for all of them. What the person sets isn't in it.
    pub options: Options,
    /// What Vim's keys remember, also while they are off.
    pub memory: VimMemory,
    /// None: no tab says its branch.
    pub checkouts: Option<Checkouts>,
    pub kept: Kept,
    pub session: Entity<Keeper>,
    pub panes: Entity<Panes>,
    /// For every window's page of what runs.
    pub reads: overterm_activity_page::Reads,
    pub disk: overterm_disk_page::Reads,
    pub told: Entity<Told>,
    pub agents: Entity<Agents>,
    pub turns: Entity<Turns>,
    pub began: Began,
    /// Nothing is read of any before a window shows the page.
    pub clusters: Entity<Clusters>,
    /// The same: no engine is asked before a window shows the page.
    pub docker: Entity<overterm_docker_page::Docker>,
    /// The same: no connection is opened before a window shows the page.
    pub databases: Entity<overterm_database_page::Databases>,
    /// The same: no collection is read before a window shows the page.
    pub apis: Entity<overterm_api_page::Apis>,
    /// The same: no vault is read before a window shows the panel.
    pub notes: Entity<overterm_notes_view::Notes>,
    pub records: Entity<Records>,
    /// Of the agents, for whoever tells what they used.
    pub logs: Logs,
    pub earlier: Reader,
    pub usage: Entity<Usage>,
    /// Whether there is a newer preview, for every window.
    pub updates: Entity<crate::updates::Updates>,
    #[cfg(target_os = "macos")]
    pub glance: Entity<Glance>,
}

impl Editing {
    /// What an agent leaves running, and what the person waits for, is said on its tab
    /// from now on; what an earlier run of the app left is asked about. Once, as the app
    /// starts.
    pub fn says_what_happens(&self, cx: &mut App) {
        let told = self.told.clone();
        let tells = move |said: overterm_activity_page::Said, cx: &mut App| {
            // Another mark is heard of as every one is.
            if !said.is_marked {
                told.update(cx, |it, cx| it.more(said.tab, cx));
            }
        };
        let settings = self.settings.clone();
        let minds = move |cx: &App| settings.read(cx).minds();
        let settings = self.settings.clone();
        let is_on = move |cx: &App| settings.read(cx).minds().looks;
        let reserved = self.began.reserved.clone();
        // Nobody waits for it: what can't be written now is tried with the next one.
        let forgets = async move { drop(reserved.forget_deleted()) };
        cx.background_executor().spawn(forgets).detach();
        self.reads.tells_what_agents_left(minds, tells.clone(), cx);
        self.reads.tells_what_came_true(is_on.clone(), tells, cx);
        // One that runs apart from the person's app isn't the next run of his.
        if !self.launch.platform.is_isolated() {
            self.reads.asks_about_an_earlier_run(LAUNCHED, is_on, cx);
            self.looks_after_the_disks(cx);
        }
    }

    /// As the person has it now, and will have it.
    fn looks_after_the_disks(&self, cx: &mut App) {
        let low = self.settings.read(cx).low_disk();
        self.disk.looks_after_the_disks(low, cx);
        let disk = self.disk.clone();
        cx.subscribe(&self.settings, move |settings, Changed(keys), cx| {
            if keys.iter().any(|key| key.starts_with("disk.")) {
                let low = settings.read(cx).low_disk();
                disk.looks_after_the_disks(low, cx);
            }
        })
        .detach();
    }

    pub fn new(
        launch: Launch,
        settings: Entity<Settings>,
        configuration: Entity<Configuration>,
        servers: &Arc<Servers>,
        cx: &mut App,
    ) -> Self {
        let environment = launch.platform.environment();
        let checkouts = Checkouts::new(&launch.platform, &launch.processes, environment.clone());
        let files = Files::new(&launch.platform, &launch.processes, environment);
        let shares_selection = !launch.platform.is_isolated();
        let terraforms = Terraforms::new(&launch, &settings, servers, cx);
        let terraform = known::terraform(&launch, &settings, &terraforms, cx);
        let kept = Kept::open(&launch.platform);
        kept.tells_pages(cx);
        let options = options(servers, &terraforms, &kept);
        let options = Options { files: Some(files), shares_selection, ..options };
        let panes = Panes::new(&launch.platform, cx);
        let logs = logs(&launch.platform);
        let readings = panes.read(cx).readings().clone();
        let hands = crate::panes::Hands(panes.clone());
        let (platform, processes) = (&launch.platform, &launch.processes);
        let holding = panes.read(cx).holding().clone();
        let reads =
            overterm_activity_page::Reads::new(readings, hands, holding, platform, processes, cx);
        let told = Told::new(&launch.platform, &settings, cx);
        let judge = terraform.read(cx).judge().clone();
        let docker = docker(&launch, &settings, cx);
        let clusters = clusters(&launch, &settings, cx);
        clusters.update(cx, |it, cx| it.begin_watching(cx));
        panes.update(cx, |it, cx| it.know_forwards(&clusters, cx));
        let began = Began::new(&launch.platform);
        let ground = overterm_database_page::Ground {
            platform: launch.platform.clone(),
            processes: launch.processes.clone(),
        };
        let databases = databases(ground, &settings, &docker, cx);
        crate::between::join(&clusters, &databases, cx);
        let apis = apis(&launch, &settings, &panes, cx);
        let given = Given {
            terraforms: &terraforms,
            judge,
            panes: &panes,
            activity: &reads,
            clusters: Asker::new(&clusters, cx),
            docker: &docker,
            began: &began,
            databases: &databases,
            apis: &apis,
        };
        let agents = Agents::new(&launch, &settings, given, cx);
        // What an agent asks over a pane, for a scenario in a real window to read and answer.
        #[cfg(feature = "e2e")]
        cx.set_global(crate::e2e_window::AgentsHere(agents.clone()));
        let usage = {
            let (platform, processes) = (&launch.platform, &launch.processes);
            crate::usage::usage(platform, processes, &settings, &agents, &panes, &told, cx)
        };
        #[cfg(target_os = "macos")]
        let glance = {
            let readings = panes.read(cx).readings().clone();
            Glance::new(&launch.platform, &settings, &readings, &usage, cx)
        };
        let turns = Turns::new(launch.platform.awake(), &settings, cx);
        clipboard(&launch.platform, &settings, &clusters, cx);
        let updates =
            crate::updates::Updates::new(&launch.platform, &launch.processes, &settings, cx);
        let disk = agents.read(cx).disk().clone();
        let earlier = earlier(&launch.platform);
        let notes = notes(&launch, &settings, cx);
        let records = Records::new(&launch, &settings, cx);
        let owners = Owners {
            docker: docker.clone(),
            databases: databases.clone(),
            bridge: agents.read(cx).bridge(),
            settings: settings.clone(),
            disk: disk.clone(),
            reserved: began.reserved.clone(),
            started: Started::new(&launch.processes),
            apps: overterm_activity::system::running_apps,
        };
        panes.update(cx, |it, _| it.know_owners(owners));
        let session = Keeper::open(&launch.platform, &settings, &agents, &panes, cx);
        let (checkouts, memory) = (Some(checkouts), VimMemory::default());
        let editing = Self {
            launch,
            settings,
            terraforms,
            terraform,
            configuration,
            options,
            memory,
            checkouts,
            kept,
            session,
            panes,
            reads,
            disk,
            told,
            agents,
            turns,
            began,
            clusters,
            docker,
            databases,
            apis,
            notes,
            records,
            logs,
            earlier,
            usage,
            updates,
            #[cfg(target_os = "macos")]
            glance,
        };
        crate::learning::install(&editing, cx);
        crate::tasks::takes_proposals(&editing, cx);
        editing
    }

    /// How the windows look by now goes into its file.
    pub fn write_kept(&self, cx: &App) {
        let kept = self.kept.clone();
        cx.background_executor().spawn(async move { kept.write() }).detach();
    }

    /// Nothing of the person's, and no server but one a test sets.
    #[cfg(test)]
    pub fn isolated(cx: &mut App) -> Self {
        Self::isolated_with(None, cx)
    }

    /// The same, with settings from the start.
    #[cfg(test)]
    pub fn isolated_with(settings: Option<&str>, cx: &mut App) -> Self {
        let launch = crate::isolated();
        if let Some(settings) = settings {
            let folder = launch.platform.folders().make(overterm_platform::Folder::Settings);
            std::fs::write(folder.unwrap().join("settings.json"), settings).unwrap();
        }
        Self::isolated_in(launch, cx)
    }

    /// The same where a test has put something beforehand.
    #[cfg(test)]
    pub fn isolated_in(launch: Launch, cx: &mut App) -> Self {
        let settings = Settings::open(&launch.platform, cx);
        let configuration = Configuration::open(&launch.platform, &settings, cx);
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Servers::new(&launch.platform, launch.processes.clone(), nothing);
        let kept = Kept::open(&launch.platform);
        kept.tells_pages(cx);
        let panes = Panes::new(&launch.platform, cx);
        let servers = Arc::new(servers);
        let terraforms = Terraforms::new(&launch, &settings, &servers, cx);
        let terraform = known::terraform(&launch, &settings, &terraforms, cx);
        let (options, memory) = (options(&servers, &terraforms, &kept), VimMemory::default());
        let logs = logs(&launch.platform);
        let readings = panes.read(cx).readings().clone();
        let hands = crate::panes::Hands(panes.clone());
        let (platform, processes) = (&launch.platform, &launch.processes);
        let holding = panes.read(cx).holding().clone();
        let reads =
            overterm_activity_page::Reads::new(readings, hands, holding, platform, processes, cx);
        let told = Told::new(&launch.platform, &settings, cx);
        let judge = terraform.read(cx).judge().clone();
        let docker = docker(&launch, &settings, cx);
        let clusters = clusters(&launch, &settings, cx);
        panes.update(cx, |it, cx| it.know_forwards(&clusters, cx));
        let began = Began::new(&launch.platform);
        let ground = overterm_database_page::Ground {
            platform: launch.platform.clone(),
            processes: launch.processes.clone(),
        };
        let databases = databases(ground, &settings, &docker, cx);
        crate::between::join(&clusters, &databases, cx);
        let apis = apis(&launch, &settings, &panes, cx);
        let given = Given {
            terraforms: &terraforms,
            judge,
            panes: &panes,
            activity: &reads,
            clusters: Asker::new(&clusters, cx),
            docker: &docker,
            began: &began,
            databases: &databases,
            apis: &apis,
        };
        let agents = Agents::new(&launch, &settings, given, cx);
        let usage = {
            let (platform, processes) = (&launch.platform, &launch.processes);
            crate::usage::usage(platform, processes, &settings, &agents, &panes, &told, cx)
        };
        #[cfg(target_os = "macos")]
        let glance = {
            let readings = panes.read(cx).readings().clone();
            Glance::new(&launch.platform, &settings, &readings, &usage, cx)
        };
        let turns = Turns::new(launch.platform.awake(), &settings, cx);
        clipboard(&launch.platform, &settings, &clusters, cx);
        let updates =
            crate::updates::Updates::new(&launch.platform, &launch.processes, &settings, cx);
        let disk = agents.read(cx).disk().clone();
        let earlier = earlier(&launch.platform);
        let notes = notes(&launch, &settings, cx);
        let records = Records::new(&launch, &settings, cx);
        let owners = Owners {
            docker: docker.clone(),
            databases: databases.clone(),
            bridge: agents.read(cx).bridge(),
            settings: settings.clone(),
            disk: disk.clone(),
            reserved: began.reserved.clone(),
            started: Started::new(&launch.processes),
            apps: std::collections::HashMap::new,
        };
        panes.update(cx, |it, _| it.know_owners(owners));
        let session = Keeper::open(&launch.platform, &settings, &agents, &panes, cx);
        let checkouts = None;
        let editing = Self {
            launch,
            settings,
            terraforms,
            terraform,
            configuration,
            options,
            memory,
            checkouts,
            kept,
            session,
            panes,
            reads,
            disk,
            told,
            agents,
            turns,
            began,
            clusters,
            docker,
            databases,
            apis,
            notes,
            records,
            logs,
            earlier,
            usage,
            updates,
            #[cfg(target_os = "macos")]
            glance,
        };
        crate::learning::install(&editing, cx);
        crate::tasks::takes_proposals(&editing, cx);
        editing
    }
}

/// The clusters, by the settings as they are and as they will be.
fn clusters(launch: &Launch, settings: &Entity<Settings>, cx: &mut App) -> Entity<Clusters> {
    let options = |settings: &Settings| overterm_kubernetes::Options::of(|key| settings.value(key));
    let now = options(settings.read(cx));
    let clusters = Clusters::new(&launch.platform, &launch.processes, now, cx);
    let file = settings.downgrade();
    let writes: overterm_kubernetes::Writes = Rc::new(move |key, becomes, cx| {
        // Of an app that ends nothing is told, which is a no.
        let written = file.update(cx, |it, cx| it.change(key, becomes, cx));
        written.unwrap_or_else(|_| futures::channel::oneshot::channel().1)
    });
    clusters.update(cx, |it, _| it.writes = Some(writes));
    let told = clusters.clone();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        if keys.iter().any(|key| key.starts_with("kubernetes.")) {
            let now = options(settings.read(cx));
            told.update(cx, |it, cx| it.set(now, cx));
        }
    })
    .detach();
    clusters
}

/// What the agents have written down of their earlier conversations.
fn earlier(platform: &Platform) -> Reader {
    let home = platform.folders().path(Folder::Home).to_owned();
    let environment = platform.environment();
    Reader::new(home, move |name| environment.get(name).map(ToOwned::to_owned))
}

/// The app's databases, run by the settings as they are and as they will be.
fn databases(
    ground: overterm_database_page::Ground,
    settings: &Entity<Settings>,
    docker: &Entity<overterm_docker_page::Docker>,
    cx: &mut App,
) -> Entity<overterm_database_page::Databases> {
    let databases = overterm_database_page::Databases::new(ground, cx);
    let wishes = settings.read(cx).databases();
    databases.update(cx, |it, cx| it.set(wishes, cx));
    let told = databases.clone();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        if keys.iter().any(|key| key.starts_with("database.")) {
            let wishes = settings.read(cx).databases();
            told.update(cx, |it, cx| it.set(wishes, cx));
        }
    })
    .detach();
    finds(&databases, docker, cx);
    databases
}

/// Found Here: Docker's list read while a Database page shows, its database
/// containers told to the page at each change, a row's connection from its
/// container's inspect.
fn finds(
    databases: &Entity<overterm_database_page::Databases>,
    docker: &Entity<overterm_docker_page::Docker>,
    cx: &mut App,
) {
    let key = databases.entity_id();
    let (shown, opened) = (docker.clone(), docker.clone());
    let finds = overterm_database_page::Finds {
        shows: Rc::new(move |is_shown, cx| {
            shown.update(cx, |it, cx| it.show(key, is_shown, cx));
        }),
        opens: Rc::new(move |id, cx| overterm_docker_page::database_of(&opened, &id, cx)),
    };
    databases.update(cx, |it, cx| it.set_finds(finds, cx));
    let told = databases.downgrade();
    cx.observe(docker, move |docker, cx| {
        let snapshot = &docker.read(cx).snapshot;
        let found = overterm_docker::database::discovery::found(
            &snapshot.containers,
            snapshot.endpoint.as_ref(),
        );
        let _ = told.update(cx, |it, cx| it.set_found(found, cx));
    })
    .detach();
}

/// The app's API client, by the settings as they are and as they will be.
fn apis(
    launch: &Launch,
    settings: &Entity<Settings>,
    panes: &Entity<Panes>,
    cx: &mut App,
) -> Entity<overterm_api_page::Apis> {
    let ground = overterm_api_page::Ground {
        platform: launch.platform.clone(),
        processes: launch.processes.clone(),
    };
    let apis = overterm_api_page::Apis::new(ground, cx);
    let sampler = panes.read(cx).readings().read(cx).sampler().clone();
    apis.update(cx, |it, _| it.set_ports(crate::browsing::checkout_ports(sampler)));
    let wishes = settings.read(cx).apis();
    apis.update(cx, |it, cx| it.set(wishes, cx));
    let told = apis.clone();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        if keys.iter().any(|key| key.starts_with("api.")) {
            let wishes = settings.read(cx).apis();
            told.update(cx, |it, cx| it.set(wishes, cx));
        }
    })
    .detach();
    apis
}

/// The vault, by the settings as they are and as they will be.
fn notes(
    launch: &Launch,
    settings: &Entity<Settings>,
    cx: &mut App,
) -> Entity<overterm_notes_view::Notes> {
    let named = settings.downgrade();
    let chooses = move |root: &Path, cx: &mut App| {
        let root = Value::String(root.to_string_lossy().into_owned());
        let _ = named.update(cx, |it, cx| it.set("notes.vaultPath", Some(root), cx));
    };
    let ground = overterm_notes_view::Ground {
        platform: launch.platform.clone(),
        chooses: Rc::new(chooses),
        git: Git::new(&launch.processes, &launch.platform.environment()),
        asks: overterm_notes_view::Asks::find(&launch.processes, &launch.platform.environment()),
        checkouts: Rc::new(crate::host::checkouts),
        open: Rc::new(crate::host::open_text),
    };
    let notes = overterm_notes_view::Notes::new(ground, cx);
    let wishes = settings.read(cx).notes();
    notes.update(cx, |it, cx| it.set(wishes, cx));
    let told = notes.clone();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        let is_theirs =
            |key: &str| key.starts_with("notes.") || key == "appearance.stripBranchNote";
        if keys.iter().any(|key| is_theirs(key)) {
            let wishes = settings.read(cx).notes();
            told.update(cx, |it, cx| it.set(wishes, cx));
        }
    })
    .detach();
    notes
}

/// The app's Docker, by the settings as they are and as they will be.
fn docker(
    launch: &Launch,
    settings: &Entity<Settings>,
    cx: &mut App,
) -> Entity<overterm_docker_page::Docker> {
    let platform = &launch.platform;
    let place = overterm_docker_page::Place {
        environment: platform.environment(),
        home: platform.folders().path(Folder::Home).to_owned(),
        is_isolated: platform.is_isolated(),
        processes: launch.processes.clone(),
        support: platform.folders().path(Folder::Support).to_owned(),
        ssh: ssh_place(platform),
    };
    let docker = overterm_docker_page::Docker::new(settings.read(cx).docker(), place, cx);
    let told = docker.clone();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        if keys.iter().any(|key| key.starts_with("docker.")) {
            let wishes = settings.read(cx).docker();
            told.update(cx, |it, cx| it.set(wishes, cx));
        }
    })
    .detach();
    docker
}

/// Where a remote engine's forwarded socket is, named for this run so that what a
/// crashed one left is known. None in a test's run, which reaches no engine over ssh.
fn ssh_place(platform: &Platform) -> Option<overterm_docker_page::SshPlace> {
    if platform.is_isolated() {
        return None;
    }
    let id = overterm_activity::system::id_of(overterm_platform::process::ProcessId::current())?;
    let name = move |key: &str| overterm_activity::origin::docker_socket(id, key);
    let folder = platform.folders().path(Folder::Temporary).to_owned();
    Some(overterm_docker_page::SshPlace { folder, name: std::sync::Arc::new(name) })
}

fn logs(platform: &Platform) -> Logs {
    let home = platform.folders().path(Folder::Home).to_owned();
    // Another folder of theirs, where the person names one.
    let environment = platform.environment();
    Logs::new(home, move |name| environment.get(name).map(ToOwned::to_owned))
}

/// What is the app's of them. The rest is as the person has it, by the settings.
fn options(servers: &Arc<Servers>, terraforms: &Entity<Terraforms>, kept: &Kept) -> Options {
    let kept = kept.clone();
    let serving = Serving::new(servers.clone()).asking(Terraforms::may_start(terraforms));
    Options {
        breadcrumb: true,
        servers: Some(serving),
        helper: Some(Terraforms::helper(terraforms)),
        others: Others::new(|file, asks, cx| crate::host::is_open_elsewhere(file, asks, cx)),
        opener: Opener::new(move |_| kept.opener().map(|it| it.1.into())),
        ..Options::default()
    }
}

/// The clipboard history, off until Settings ▸ Clipboard turns it on, following them.
fn clipboard(
    platform: &overterm_platform::Platform,
    settings: &Entity<Settings>,
    clusters: &Entity<Clusters>,
    cx: &mut App,
) {
    // A pane pinned to a cluster, or running a shell in a pod, copies what is one of
    // Overterm's secrets: marked so, the history never keeps it. An isolated run's panes write
    // to their own clipboards.
    if let Some(pasteboard) = platform.pasteboard() {
        let clusters = clusters.clone();
        let marks: overterm_terminal::SecretCopies = Rc::new(move |pane, text, cx| {
            let pinned =
                clusters.read(cx).pin_of(pane).is_some() || crate::lines::is_in_pod(pane, cx);
            if pinned {
                pasteboard.write_text(text, &overterm_clipboard::marks::ON_A_SECRET);
            }
            pinned
        });
        overterm_terminal::mark_secret_copies(marks, cx);
    }
    let history = overterm_clipboard_view::History::start(platform, cx);
    history.update(cx, |it, cx| it.apply(settings.read(cx).clipboard(), cx));
    // The panel's second list: the person's own snippets, the Snippets panel's one list.
    let kept = overterm_snippets_view::kept(overterm_snippets::file(platform.folders()), cx);
    history.update(cx, |it, _| {
        it.set_snippets(std::rc::Rc::new(move |cx| kept.read(cx).snippets().to_vec()));
    });
    cx.subscribe(settings, move |settings, _: &crate::settings::Changed, cx| {
        let options = settings.read(cx).clipboard();
        history.update(cx, |it, cx| it.apply(options, cx));
    })
    .detach();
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

    /// Whatever is written after the scheme: none is a file of that name.
    #[test]
    fn a_link_is_no_file() {
        for link in ["overterm://attention", "Overterm-Preview://run?x", "overterm-preview:"] {
            assert_eq!(of(link.into()), Some(Asked::Link(link.into())));
        }
        assert!(matches!(of("overterm".into()), Some(Asked::File(_))));
    }
}
