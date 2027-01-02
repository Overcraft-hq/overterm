//! A compose project's Up, its watch and its profiles, and the checkout's
//! stack before it runs.
//!
//! - **An Up looks at the ports first** (`u`): Compose is asked which host
//!   ports the stack would publish, each looked for among the other stacks'
//!   containers and on this computer. One taken, or a name another
//!   checkout's stack has, asks first; Up on Free Ports (`U`) writes an
//!   override into Overterm's folder (`overterm_docker::port_store`) and runs
//!   the stack under a name of its own on free ports, and every later Up uses
//!   it. The repository's compose files are never written.
//! - **What only the files say** (`overterm_docker::facts`: what `compose
//!   watch` watches, the profiles) is asked of Compose when a project's verbs
//!   are drawn, and kept for the page's life.
//! - **The checkout's stack before it runs**: the tab in front's checkout's
//!   compose files as Compose reads them, read only while the page shows,
//!   listed first with its Up.
//!
//! Every command still goes to a terminal tab for Return.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Window};
use jiff::Timestamp;
use overterm_docker::compose::{self, ComposeConfig, ComposeProject};
use overterm_docker::compose_ports::{self, Holder, PlanInput, PortKey, PortPlan};
use overterm_docker::facts::{self, ComposeFacts};
use overterm_docker::models::ContainerSummary;
use overterm_docker::port_store::{self, KeptMove, Override, PortStore};
use overterm_docker::worktree_stacks;
use overterm_platform::process::Cancel;
use overterm_window::Confirmation;

use crate::hub::Docker;
use crate::page::DockerPage;
use crate::panel::Typed;

/// Up on Free Ports: asked first (an Up), or moving what is taken (`U`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreePorts {
    Ask,
    Yes,
}

/// An Up's files on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The checkout's compose files (as Compose takes them).
    pub base: Vec<String>,
    /// Compose's project folder.
    pub folder: String,
    /// The name it runs as now.
    pub running: Option<String>,
    /// Where its tab runs.
    pub directory: PathBuf,
}

/// What is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpRequest {
    pub services: Vec<String>,
    pub profiles: Vec<String>,
    pub free: FreePorts,
}

impl UpRequest {
    pub fn plain(free: FreePorts) -> Self {
        Self { services: Vec::new(), profiles: Vec::new(), free }
    }
}

const VERB: &str = "up -d";

pub(crate) fn dot_env(folder: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(folder.join(".env"))
        .map(|it| overterm_api::collection::parse_dot_env(&it))
        .unwrap_or_default()
}

impl Docker {
    /// The overrides, opened at first use.
    pub(crate) fn ports(&mut self) -> Option<&mut PortStore> {
        if self.ports.is_none() {
            let folder = self
                .ports_folder
                .clone()
                .or_else(|| self.place().map(|it| it.support.join("Compose").join("Ports")))?;
            self.ports = Some(PortStore::open(&folder));
        }
        self.ports.as_mut()
    }

    /// Forgets the ports of checkouts that were deleted, once a start: a removed worktree's
    /// would stay taken for the others.
    pub(crate) fn forgets_gone_ports(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.ports().cloned() else { return };
        if store.overrides.is_empty() {
            return;
        }
        let looked = cx.background_spawn(async move { store.gone() });
        cx.spawn(async move |this, cx| {
            let gone = looked.await;
            let _ = this.update(cx, |it, cx| {
                if let Some(store) = it.ports().filter(|_| !gone.is_empty()) {
                    store.prune(&gone);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A test's folder for them.
    pub fn use_ports(&mut self, folder: PathBuf) {
        self.ports_folder = Some(folder);
        self.ports = None;
    }
}

impl DockerPage {
    /// The checkout's files for an Up: a project's labels' (none of ours, all
    /// on this computer), one before it runs its checkout's as Compose finds
    /// them. None when they aren't here: the Up is typed as it always was.
    pub(crate) fn up_setup(
        &mut self,
        project: &ComposeProject,
        cx: &mut Context<Self>,
    ) -> Option<Setup> {
        let exists = |path: &str| Path::new(path).is_file();
        if project.planned {
            let checkout = PathBuf::from(project.working_dir.as_ref()?);
            let files = port_store::compose_files(&checkout, &dot_env(&checkout));
            if files.is_empty() || !files.iter().all(|it| it.is_file()) {
                return None;
            }
            let folder = port_store::project_folder(&checkout, &dot_env(&checkout))?;
            let base: Vec<String> = files.iter().map(|it| port_store::compose_path(it)).collect();
            let hub = self.hub.read(cx);
            let running = hub.snapshot.projects.iter().find(|it| {
                it.working_dir.as_deref() == Some(folder.as_str()) && compose::replaces(it, project)
            });
            let running = running.map(|it| it.name.clone());
            return Some(Setup { base, folder, running, directory: checkout });
        }
        let folder = project.working_dir.clone()?;
        let ours = self.hub.update(cx, |it, _| {
            it.ports().map(|store| {
                project
                    .config_files
                    .iter()
                    .filter(|it| store.is_ours(it))
                    .cloned()
                    .collect::<Vec<_>>()
            })
        });
        let ours = ours.unwrap_or_default();
        let base: Vec<String> =
            project.config_files.iter().filter(|it| !ours.contains(it)).cloned().collect();
        if base.is_empty() || !base.iter().all(|it| exists(it)) {
            return None;
        }
        let directory = PathBuf::from(&folder);
        Some(Setup { base, folder, running: Some(project.name.clone()), directory })
    }

    /// The override kept for it: a project's by its name or file, a
    /// checkout's by its folder.
    fn kept_override(
        &mut self,
        project: &ComposeProject,
        setup: &Setup,
        cx: &mut Context<Self>,
    ) -> Option<Override> {
        let folder = setup.folder.clone();
        self.hub.update(cx, |it, _| {
            let store = it.ports()?;
            if project.planned {
                store.override_in(&folder).cloned()
            } else {
                store.override_of(project, None).cloned()
            }
        })
    }

    /// The command for a project's verb, its files as the store says them.
    pub(crate) fn compose_line(
        &mut self,
        project: &ComposeProject,
        verb: &str,
        services: &[String],
        profiles: &[String],
        cx: &mut Context<Self>,
    ) -> String {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let folder = project.working_dir.as_deref().map(PathBuf::from);
        let checkout_folder =
            folder.as_deref().and_then(|it| port_store::project_folder(it, &dot_env(it)));
        let line = self.hub.update(cx, |it, _| {
            let store = it.ports()?;
            let kept = store.override_of(project, checkout_folder.as_deref()).cloned();
            let base = kept.as_ref().map(|it| it.base_files.clone()).unwrap_or_default();
            Some(store.command(
                project,
                kept.as_ref(),
                &base,
                verb,
                services,
                profiles,
                endpoint.as_ref(),
            ))
        });
        line.unwrap_or_else(|| {
            overterm_docker::commands::compose(
                project,
                verb,
                services,
                profiles,
                endpoint.as_ref(),
                None,
            )
        })
    }

    /// An Up: typed at once when there is nothing to look at, else once the
    /// ports have been.
    pub(crate) fn start_up(
        &mut self,
        project: ComposeProject,
        request: UpRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(setup) = self.up_setup(&project, cx) else {
            if request.free == FreePorts::Yes {
                return self.refuse(cannot_move(&project), cx);
            }
            return self.run_written(&project, None, &request, window, cx);
        };
        let kept = self.kept_override(&project, &setup, cx);
        let cli = match self.hub.read(cx).cli() {
            Ok(cli) => cli,
            Err(_) => {
                return match kept {
                    Some(kept) => self.run_kept(&kept, &setup, &request, window, cx),
                    None => self.run_written(&project, Some(&setup), &request, window, cx),
                };
            }
        };
        let hub = self.hub.read(cx);
        let known_version = hub.compose_version.clone();
        let containers = hub.snapshot.containers.clone();
        let projects = hub.snapshot.projects.clone();
        let remote = hub.snapshot.published_host.is_some();
        let (reserved_ports, reserved_names) = self
            .hub
            .update(cx, |it, _| {
                it.ports().map(|store| {
                    (store.reserved_ports(&setup.folder), store.reserved_names(&setup.folder))
                })
            })
            .unwrap_or_default();
        let tag = crate::rows::Name::Group(format!(
            "project:{}",
            setup.running.clone().unwrap_or_else(|| project.name.clone())
        ));
        self.busy.insert(tag.clone());
        cx.notify();
        let (asked, keep) = (setup.clone(), kept.as_ref().map(Override::moves).unwrap_or_default());
        let running = kept.as_ref().map(|it| it.project.clone()).or_else(|| setup.running.clone());
        let profiles = request.profiles.clone();
        let looked = cx.background_spawn(async move {
            let cancel = Cancel::new();
            let version = known_version.or_else(|| cli.compose_version(&cancel));
            let supported = version.as_deref().is_some_and(compose_ports::supports_override);
            if !supported {
                return Looked { version, config: None, plan: None, stamp: BTreeMap::new() };
            }
            let stamp = port_store::stamp(&asked.base, &asked.folder);
            let config = cli.stack_config(&asked.base, Path::new(&asked.folder), &cancel);
            let plan = config.as_ref().map(|config| {
                plan(
                    config,
                    &asked,
                    running.as_deref(),
                    &profiles,
                    &keep,
                    &containers,
                    &projects,
                    remote,
                    &reserved_ports,
                    &reserved_names,
                )
            });
            Looked { version, config, plan, stamp }
        });
        cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            let _ = this.update_in(cx, |it, window, cx| {
                it.busy.remove(&tag);
                it.looked(project, setup, kept, request, looked, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn looked(
        &mut self,
        project: ComposeProject,
        setup: Setup,
        kept: Option<Override>,
        request: UpRequest,
        looked: Looked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(version) = &looked.version {
            let version = version.clone();
            self.hub.update(cx, |it, _| it.compose_version = Some(version));
        }
        let supported = looked.version.as_deref().is_some_and(compose_ports::supports_override);
        if !supported {
            if let Some(kept) = kept {
                let why = looked.version.map_or_else(
                    || "docker compose version didn't answer".to_owned(),
                    |it| format!("this is Docker Compose {it}, and its !override tag needs 2.24.4 or later"),
                );
                self.problem = Some(format!(
                    "{}'s ports weren't looked at — {why}. It is up with the override kept for it, as last written.",
                    kept.project
                ));
                return self.run_kept(&kept, &setup, &request, window, cx);
            }
            if request.free == FreePorts::Yes {
                self.problem = Some(format!(
                    "Up on Free Ports needs Docker Compose 2.24.4 or later — its !override tag; {}",
                    looked.version.map_or_else(
                        || "docker compose version didn't answer.".to_owned(),
                        |it| format!("this is {it}.")
                    )
                ));
            }
            return self.run_written(&project, Some(&setup), &request, window, cx);
        }
        let (Some(config), Some(plan)) = (looked.config, looked.plan) else {
            // Compose says what is wrong in the tab.
            return match kept {
                Some(kept) => self.run_kept(&kept, &setup, &request, window, cx),
                None => self.run_written(&project, Some(&setup), &request, window, cx),
            };
        };
        if let Some(kept) = kept {
            // Chosen before: written again from the files as they are now.
            let said = compose_ports::changes(&kept.moves(), &plan.moves, &config);
            if !plan.changes() {
                self.hub.update(cx, |it, _| {
                    if let Some(store) = it.ports() {
                        store.forget(&kept.folder);
                    }
                });
                self.said = Some(if said.is_empty() {
                    format!(
                        "{} needs no ports of its own any more: Overterm forgot them.",
                        kept.project
                    )
                } else {
                    format!(
                        "{} is on its compose file's ports again — {}.",
                        kept.project,
                        said.join("; ")
                    )
                });
                return self.run_written(&project, Some(&setup), &request, window, cx);
            }
            let refreshed = made(&setup, &plan, &config, kept.made.clone(), looked.stamp);
            if self.save(&refreshed, &plan, &config, cx) {
                if !said.is_empty() {
                    self.said = Some(format!("{}: {}.", kept.project, said.join("; ")));
                }
                self.run_kept(&refreshed, &setup, &request, window, cx);
            }
            return;
        }
        if !plan.changes() || (request.free == FreePorts::Ask && !plan.needs_asking()) {
            if request.free == FreePorts::Yes {
                match plan.unmovable.first() {
                    Some(stuck) => {
                        self.problem = Some(format!(
                            "No free port near {} for {}: {} is up as written.",
                            stuck.port, stuck.service, plan.name
                        ));
                    }
                    None => {
                        self.said = Some(format!(
                            "Nothing to move: every port {} asks for is free.",
                            plan.name
                        ))
                    }
                }
            }
            return self.run_written(&project, Some(&setup), &request, window, cx);
        }
        match request.free {
            FreePorts::Yes => {
                self.free_ports(&plan, &config, &setup, looked.stamp, &request, window, cx)
            }
            FreePorts::Ask => {
                let home = self.hub.read(cx).home().map(|it| it.to_string_lossy().into_owned());
                let (title, detail) = compose_ports::question(&plan, home.as_deref());
                let mut lines: Vec<gpui::SharedString> = detail
                    .lines()
                    .filter(|it| !it.is_empty())
                    .map(|it| it.to_owned().into())
                    .collect();
                lines.push(
                    "Up as Written, in the project's menu, starts it as its files say.".into(),
                );
                let asks = Confirmation {
                    title: title.into(),
                    scope: self.question_scope(cx),
                    lines,
                    button: "Up on Free Ports".into(),
                    ..Confirmation::default()
                };
                let page = cx.weak_entity();
                let stamp = looked.stamp;
                let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
                    if yes {
                        let _ = page.update(cx, |it, cx| {
                            it.free_ports(&plan, &config, &setup, stamp, &request, window, cx)
                        });
                    }
                };
                let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
            }
        }
    }

    pub(crate) fn question_scope(&self, cx: &App) -> Option<gpui::SharedString> {
        let snapshot = &self.hub.read(cx).snapshot;
        let endpoint = snapshot.endpoint.as_ref()?;
        Some(endpoint.confirmation_scope(snapshot.runtime).into())
    }

    /// The override made, kept and used.
    #[allow(clippy::too_many_arguments)]
    fn free_ports(
        &mut self,
        plan: &PortPlan,
        config: &ComposeConfig,
        setup: &Setup,
        stamp: BTreeMap<String, String>,
        request: &UpRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = made(setup, plan, config, Timestamp::now().to_string(), stamp);
        if self.save(&kept, plan, config, cx) {
            self.run_kept(&kept, setup, request, window, cx);
        }
        if let Some(stuck) = plan.unmovable.first() {
            self.problem = Some(format!(
                "No free port near {} for {}: it stays as written.",
                stuck.port, stuck.service
            ));
        }
    }

    fn save(
        &mut self,
        kept: &Override,
        plan: &PortPlan,
        config: &ComposeConfig,
        cx: &mut Context<Self>,
    ) -> bool {
        let yaml = compose_ports::override_yaml(plan, config, &kept.folder);
        let saved =
            self.hub.update(cx, |it, _| it.ports().map(|store| store.save(kept.clone(), &yaml)));
        match saved {
            Some(Ok(())) => true,
            Some(Err(error)) => {
                self.problem =
                    Some(format!("Up on Free Ports couldn't write its override: {error}"));
                false
            }
            None => {
                self.problem =
                    Some("Up on Free Ports has nowhere to keep its override in this run.".into());
                false
            }
        }
    }

    /// With the override: the checkout's files, then it, under its name.
    fn run_kept(
        &mut self,
        kept: &Override,
        setup: &Setup,
        request: &UpRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let file = self.hub.update(cx, |it, _| it.ports().map(|store| store.file_of(kept)));
        let mut files = setup.base.clone();
        files.extend(file.map(|it| it.to_string_lossy().into_owned()));
        let line = overterm_docker::commands::compose_named(
            Some(&kept.project),
            &files,
            VERB,
            &request.services,
            &request.profiles,
            endpoint.as_ref(),
        );
        self.type_line(Typed { line, folder: Some(setup.directory.clone()) }, window, cx);
    }

    /// As the files say: a project by its labels with its own files; one
    /// before it runs in its folder with none — Compose names it from them.
    pub(crate) fn run_written(
        &mut self,
        project: &ComposeProject,
        setup: Option<&Setup>,
        request: &UpRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let files = setup.map(|it| it.base.clone());
        let line = overterm_docker::commands::compose(
            project,
            VERB,
            &request.services,
            &request.profiles,
            endpoint.as_ref(),
            files.as_deref(),
        );
        let folder = project.working_dir.clone().map(Into::into);
        self.type_line(Typed { line, folder }, window, cx);
    }

    /// Back to the File's Ports…: the project's override forgotten, asked
    /// first. Its containers keep their ports until its next Up.
    pub(crate) fn ask_forget_ports(
        &mut self,
        project: &ComposeProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = self.hub.update(cx, |it, _| {
            it.ports().and_then(|store| store.override_of(project, None).cloned())
        });
        let Some(kept) = kept else { return };
        let asks = Confirmation {
            title: "Back to the compose file's ports?".into(),
            lines: vec![format!(
                "Overterm forgets {} for {}. Its containers keep them until it is next up; then they ask for the file's ports again.",
                kept.summary(),
                kept.folder
            )
            .into()],
            button: "Forget".into(),
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |it, cx| {
                    it.hub.update(cx, |it, _| {
                        if let Some(store) = it.ports() {
                            store.forget(&kept.folder);
                        }
                    });
                    cx.notify();
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Whether the project has ports of its own.
    pub(crate) fn has_own_ports(&self, project: &ComposeProject, cx: &App) -> bool {
        let hub = self.hub.read(cx);
        hub.ports.as_ref().is_some_and(|store| store.override_of(project, None).is_some())
    }

    // MARK: What the files say

    /// What is known of the project's files; a read started when it isn't.
    pub(crate) fn facts_of(
        &self,
        project: &ComposeProject,
        cx: &Context<Self>,
    ) -> Option<ComposeFacts> {
        if project.planned {
            let watched: Vec<String> = project
                .services
                .iter()
                .filter(|it| it.spec.as_ref().is_some_and(|it| it.watched))
                .map(|it| it.name.clone())
                .collect();
            let mut profiles: Vec<String> = project
                .services
                .iter()
                .flat_map(|it| it.spec.iter().flat_map(|it| it.profiles.clone()))
                .collect();
            profiles.sort();
            profiles.dedup();
            return Some(ComposeFacts { watched, profiles, ..ComposeFacts::default() });
        }
        if let Some(known) = self.facts.get(&project.name) {
            self.look_at_stamp(project, cx);
            return Some(known.clone());
        }
        if self.facts_reading.borrow_mut().insert(project.name.clone()) {
            self.read_facts(project.clone(), cx);
        }
        None
    }

    fn read_facts(&self, project: ComposeProject, cx: &Context<Self>) {
        let hub = self.hub.read(cx);
        let cli = hub.cli();
        let home = hub.home().map_or_else(std::env::temp_dir, Path::to_path_buf);
        let ours: HashSet<String> = hub
            .ports
            .as_ref()
            .map(|store| {
                project.config_files.iter().filter(|it| store.is_ours(it)).cloned().collect()
            })
            .unwrap_or_default();
        let files: Vec<String> =
            project.config_files.iter().filter(|it| !ours.contains(*it)).cloned().collect();
        let name = project.name.clone();
        let stamping = project.clone();
        let read = cx.background_spawn(async move {
            // Before the read: an edit while Compose reads is seen next time.
            let stamp = facts::stamp(&stamping);
            let Ok(cli) = cli else {
                let facts = ComposeFacts {
                    problem: Some(
                        "docker isn't on this computer, or this run may not start it.".into(),
                    ),
                    ..ComposeFacts::default()
                };
                return (stamp, facts);
            };
            let arguments = facts::arguments(&name, &files, None);
            let timeout = std::time::Duration::from_secs(15);
            (stamp, facts::read(&cli, &arguments, &home, timeout, &Cancel::new()))
        });
        let name = project.name;
        cx.spawn(async move |this, cx| {
            let (stamp, facts) = read.await;
            let _ = this.update(cx, |it, cx| {
                it.facts_reading.borrow_mut().remove(&name);
                it.facts_stamps
                    .borrow_mut()
                    .insert(name.clone(), (stamp, std::time::Instant::now()));
                it.facts.insert(name, facts);
                cx.notify();
            });
        })
        .detach();
    }

    /// Its files looked at again, at most every few seconds while what they
    /// say is drawn: changed since they were read, they are read again.
    fn look_at_stamp(&self, project: &ComposeProject, cx: &Context<Self>) {
        const OFTEN: std::time::Duration = std::time::Duration::from_secs(3);
        {
            let mut stamps = self.facts_stamps.borrow_mut();
            let Some((_, at)) = stamps.get_mut(&project.name) else { return };
            if at.elapsed() < OFTEN || self.facts_reading.borrow().contains(&project.name) {
                return;
            }
            *at = std::time::Instant::now();
        }
        let looked = project.clone();
        let now = cx.background_spawn(async move { facts::stamp(&looked) });
        let project = project.clone();
        cx.spawn(async move |this, cx| {
            let now = now.await;
            let _ = this.update(cx, |it, cx| {
                let was = it.facts_stamps.borrow().get(&project.name).map(|it| it.0.clone());
                if was.is_some_and(|was| was != now)
                    && it.facts_reading.borrow_mut().insert(project.name.clone())
                {
                    it.read_facts(project, cx);
                }
            });
        })
        .detach();
    }

    /// `docker compose watch` in a tab, when a service of it has a
    /// `develop.watch`.
    pub(crate) fn watch(
        &mut self,
        project: &ComposeProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = self.compose_line(project, "watch", &[], &[], cx);
        let folder = project.working_dir.clone().map(Into::into);
        self.type_line(Typed { line, folder }, window, cx);
    }

    // MARK: The checkout's stack before it runs

    /// The tab in front is in `directory`: its checkout's stack read, while
    /// the page shows.
    pub(crate) fn look_at_folder(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.front_folder == directory {
            return;
        }
        self.front_folder = directory;
        self.read_plan(cx);
    }

    /// Read again when the page shows, or the tab in front moved.
    pub(crate) fn read_plan(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = self.front_folder.clone().filter(|_| self.reads()) else { return };
        let hub = self.hub.read(cx);
        let home = hub.home().map(Path::to_path_buf);
        let cli = hub.cli();
        // The repository's worktrees, for the rail's stacks side by side.
        let git = self
            .rail_shown
            .then(|| hub.place())
            .flatten()
            .and_then(|it| overterm_git::program::Git::new(&it.processes, &it.environment));
        let listed = cx.background_spawn({
            let directory = directory.clone();
            let home = home.clone();
            async move {
                let checkout = overterm_platform::checkout_of(&directory, home.as_deref());
                let git = git.filter(|_| checkout.join(".git").symlink_metadata().is_ok());
                git.map(|git| worktrees(&git, &checkout)).unwrap_or_default()
            }
        });
        let read = cx.background_spawn(async move {
            let checkout = overterm_platform::checkout_of(&directory, home.as_deref());
            // A folder in no checkout is no place to look: it may be a disk.
            if checkout.join(".git").symlink_metadata().is_err() {
                return None;
            }
            let files = port_store::compose_files(&checkout, &dot_env(&checkout));
            if files.is_empty() {
                return Some((checkout, Ok(None)));
            }
            let Ok(cli) = cli else { return Some((checkout, Ok(None))) };
            let words = ["compose", "config", "--format", "json"].map(str::to_owned);
            let answer = cli.compose_config(
                &words,
                Some(&checkout),
                std::time::Duration::from_secs(15),
                &Cancel::new(),
            );
            let planned = match answer {
                Ok(json) => match ComposeConfig::parse(&json) {
                    Ok(config) if !config.services.is_empty() => {
                        Ok(Some(config.project(&checkout.to_string_lossy())))
                    }
                    Ok(_) => Ok(None),
                    Err(_) => Err("Compose's answer isn't a project.".to_owned()),
                },
                Err(overterm_docker::cli::CliError::Exited { status, stderr }) => {
                    Err(ComposeConfig::message(status, &stderr))
                }
                Err(overterm_docker::cli::CliError::Cancelled) => Ok(None),
            };
            Some((checkout, planned))
        });
        self.plan_task = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let listed = listed.await;
            let _ = this.update(cx, |it, cx| {
                (it.worktrees, it.with_compose) = listed;
                it.checkout = read.as_ref().map(|it| it.0.clone());
                match read {
                    None => (it.planned, it.plan_problem) = (None, None),
                    Some((_, Ok(planned))) => (it.planned, it.plan_problem) = (planned, None),
                    // A half-saved file doesn't make the stack vanish.
                    Some((_, Err(problem))) => it.plan_problem = Some(problem),
                }
                it.make(cx);
            });
        }));
    }
}

/// The checkout's repository's worktrees — none but itself, nothing — and
/// which of them has a compose file, by path.
fn worktrees(
    git: &overterm_git::program::Git,
    checkout: &Path,
) -> (Vec<worktree_stacks::Worktree>, HashSet<String>) {
    let Ok(said) = git.run(checkout, &["worktree", "list", "--porcelain"], &Cancel::new()) else {
        return Default::default();
    };
    let listed: Vec<worktree_stacks::Worktree> = overterm_git::worktree::parse(&said.text)
        .into_iter()
        .filter(|it| !it.bare && !it.prunable)
        .map(|it| worktree_stacks::Worktree { name: it.display_name(), path: it.path })
        .collect();
    if listed.len() < 2 {
        return Default::default();
    }
    let with_compose = listed
        .iter()
        .filter(|it| {
            let folder = Path::new(&it.path);
            !port_store::compose_files(folder, &dot_env(folder)).is_empty()
        })
        .map(|it| it.path.clone())
        .collect();
    (listed, with_compose)
}

fn cannot_move(project: &ComposeProject) -> String {
    match (project.planned, &project.working_dir) {
        (true, _) => "Up on Free Ports can't move the stack's ports: the checkout's compose files aren't all there.".into(),
        (false, None) => format!("Up on Free Ports can't move {}'s ports: Compose didn't say where it ran.", project.name),
        (false, Some(_)) => format!("Up on Free Ports can't move {}'s ports: its compose files aren't on this computer.", project.name),
    }
}

struct Looked {
    version: Option<String>,
    config: Option<ComposeConfig>,
    plan: Option<PortPlan>,
    stamp: BTreeMap<String, String>,
}

fn made(
    setup: &Setup,
    plan: &PortPlan,
    config: &ComposeConfig,
    made: String,
    stamp: BTreeMap<String, String>,
) -> Override {
    Override {
        folder: setup.folder.clone(),
        project: plan.name.clone(),
        file_name: config.name.clone(),
        base_files: setup.base.clone(),
        moves: plan.moves.iter().map(KeptMove::from).collect(),
        made,
        stamp: Some(stamp),
    }
}

/// What the stack would run into now, and where its ports would go.
#[allow(clippy::too_many_arguments)]
fn plan(
    config: &ComposeConfig,
    setup: &Setup,
    running: Option<&str>,
    profiles: &[String],
    keep: &[compose_ports::PortMove],
    containers: &[ContainerSummary],
    projects: &[ComposeProject],
    remote: bool,
    reserved_ports: &HashSet<i64>,
    reserved_names: &BTreeMap<String, String>,
) -> PortPlan {
    let folder = setup.folder.as_str();
    let (name, holder) =
        compose_ports::project_name(&config.name, folder, running, projects, reserved_names);
    let own = |it: &ContainerSummary| {
        it.compose_project() == Some(name.as_str()) && it.compose_working_dir() == Some(folder)
    };
    // A remote engine's ports are its host's: only its containers count.
    let is_bound = |port: i64, proto: &str| !remote && compose_ports::is_bound(port, proto);
    let mut wanted: Vec<PortKey> = Vec::new();
    for service in &config.services {
        for port in &service.ports {
            if let Some(host) = port.host_port() {
                let key = PortKey { port: host, proto: port.proto.clone() };
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
        }
    }
    let taken: HashMap<PortKey, Holder> = compose_ports::taken(&wanted, containers, own, is_bound);
    let active = compose_ports::active_profiles(&dot_env(Path::new(folder)), profiles);
    let is_free =
        |port: i64, proto: &str| compose_ports::is_free(port, proto, containers, own, is_bound);
    PortPlan::make(
        config,
        &PlanInput {
            active: &active,
            taken: &taken,
            is_free: &is_free,
            reserved: reserved_ports,
            keep,
            name: &name,
            name_holder: holder.as_deref(),
        },
    )
}
