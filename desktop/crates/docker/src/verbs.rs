//! What can be done to the rows that are chosen: one list, for the right-click
//! menu and the keys, a verb that can't be done greyed with why — never
//! hidden.
//!
//! Start, stop, restart and pause go to the engine at once, as Swift's do on
//! an engine that isn't production. What can't be undone asks first, saying
//! what it reaches: removing a container, an image, a volume or a network,
//! killing, and a project's Down. What takes long or prints as it goes — a
//! shell, a followed log, a project's Up and Down — is typed into a new tab
//! for Return: the page runs no `docker` itself.

use std::collections::HashSet;

use gpui::{App, AppContext as _, Context, KeyDownEvent, SharedString, Window};
use overterm_docker::compose::ComposeProject;
use overterm_docker::engine::{ContainerAction, DockerError};
use overterm_docker::engines::Write;
use overterm_docker::image_updates::UpdateState;
use overterm_docker::model::Resource;
use overterm_docker::models::{ContainerState, ContainerSummary, ImageSummary};
use overterm_docker::{apple, commands, compose_down};
use overterm_resource_list::typed;
use overterm_window::{Confirmation, Entry, MenuItem};

use crate::page::DockerPage;
use crate::panel::Typed;
use crate::rows::{Col, Name, Row};

/// The selection's keys, for the sheet.
pub const KEYS_OF_THE_ROW: &[(&str, &str)] = &[
    ("s", "Start or stop"),
    ("r", "Restart"),
    ("p", "Pause or unpause"),
    ("e", "A shell in it, in the detail's Terminal tab"),
    (
        "a",
        "Ask an agent why the selected container failed — how it ended, its last log lines, its compose service",
    ),
    (",", "Settings: its memory, CPUs and restart policy, changed in place"),
    ("t", "Follow its logs in a terminal tab"),
    ("q", "A database's own client — psql, redis-cli… — signed in from its env, in a terminal tab"),
    ("d", "A database's connection in the Database page's form, filled in"),
    (
        "u",
        "A compose project's up, in a terminal tab — another checkout's ports or name taken, asked first",
    ),
    ("U", "Compose up on free ports — this checkout's own, an override in Overterm's folder"),
    ("w", "Compose watch, in a terminal tab — when a service has develop.watch"),
    ("D", "A compose project's down, in a terminal tab (asks first)"),
    ("⌫", "Remove (asks first)"),
];

/// What is typed into a new tab for a container, for Return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Shell,
    FollowLogs,
}

/// What a verb does.
#[derive(Clone, Debug)]
pub enum Does {
    /// To these containers, at once.
    Act(ContainerAction, Vec<ContainerSummary>),
    /// SIGKILL, asked first.
    Kill(Vec<ContainerSummary>),
    /// Asked first.
    Remove(Vec<Name>),
    Type(Line),
    /// A shell in the detail's Terminal tab.
    ShellHere(Box<ContainerSummary>),
    /// The settings sheet.
    Settings(Box<ContainerSummary>),
    /// The rename sheet.
    Rename(Box<ContainerSummary>),
    /// Its inspect read, then the name asked.
    SaveAsImage(Box<ContainerSummary>),
    /// `up` or `down` of a project, in a tab; down asked first.
    Compose(ComposeProject, &'static str),
    /// Up, the ports looked at first; with profiles.
    Up(ComposeProject, crate::compose::FreePorts, Vec<String>),
    /// Up as its files say, nothing looked at.
    UpWritten(ComposeProject),
    Watch(ComposeProject),
    /// Back to the file's ports, asked first.
    ForgetPorts(ComposeProject),
    Copy(String),
    /// Scout asked of the image, on its Vulnerabilities tab.
    Scan(Box<ImageSummary>),
    /// `docker scout <verb> <name>`, in a tab.
    ScoutInTab(&'static str, String),
    /// Their tags asked of their registries.
    CheckUpdates(Vec<ImageSummary>),
    StopChecking,
    /// Their newer images pulled, in a tab.
    PullUpdates(Vec<ImageSummary>),
    /// The tag pulled again, in a tab.
    PullAgain(String),
    /// A line typed into a tab as it is: a build's log, a model's chat, an
    /// Apple container's shell.
    Typed(String),
    /// A line typed into a tab where it says.
    TypedIn(Typed),
    /// Its own database client, signed in from its env, in a tab.
    Client(Box<ContainerSummary>),
    /// The connection it gives, in the Database page's form.
    OpenDatabase(Box<ContainerSummary>),
    /// Apple's `container <verb> <id>`, run now.
    Apple(&'static str, String),
    /// Removed, asked first.
    AppleRemove(String),
    /// The chosen rows as text, the list's columns: CSV, or TSV for a
    /// spreadsheet's paste.
    CopyRows(Vec<Name>, overterm_database::export::Format),
    /// The whole list as CSV, to a file the person names.
    ExportList,
    /// Its brief read, handed to an agent.
    AskWhy(Box<ContainerSummary>),
    /// A model removed from Model Runner, asked first.
    RemoveModel {
        id: String,
        reference: String,
    },
    /// A compose verb for one service, in a tab in the project's folder:
    /// `up -d --build`, `pull`, `run --rm`, `logs -f --tail 100`.
    Service(ComposeProject, String, &'static str),
    /// The project's Logs tab, narrowed to the service.
    ShowLogs(String, String),
}

/// One thing that can be done to the selection.
#[derive(Clone, Debug)]
pub struct Verb {
    pub title: String,
    pub key: Option<&'static str>,
    /// Why it can't be done; greyed with it.
    pub refused: Option<String>,
    pub does: Does,
    /// A line before it in a menu.
    pub apart: bool,
}

pub(crate) fn verb(title: impl Into<String>, key: Option<&'static str>, does: Does) -> Verb {
    Verb { title: title.into(), key, refused: None, does, apart: false }
}

impl Verb {
    pub(crate) fn refused(mut self, why: Option<&str>) -> Self {
        self.refused = why.map(str::to_owned);
        self
    }

    pub(crate) fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
}

const NOT_RUNNING: &str = "It isn't running.";

fn several(count: usize, one: &str, many: &str) -> String {
    if count <= 1 { one.to_owned() } else { format!("{many} {count} Containers") }
}

impl DockerPage {
    /// The rows chosen, in their order.
    fn chosen_rows(&self, chosen: &[Name]) -> Vec<Row> {
        let rows =
            chosen.iter().filter_map(|name| self.rows().iter().find(|it| it.name() == *name));
        rows.cloned().collect()
    }

    /// Everything that can be done to the chosen rows, in the menu's order.
    pub(crate) fn verbs(&self, chosen: &[Name], cx: &Context<Self>) -> Vec<Verb> {
        self.read_only(self.every_verb(chosen, cx), cx)
    }

    fn every_verb(&self, chosen: &[Name], cx: &Context<Self>) -> Vec<Verb> {
        let rows = self.chosen_rows(chosen);
        let snapshot = &self.hub.read(cx).snapshot;
        let containers: Vec<ContainerSummary> = rows
            .iter()
            .filter_map(|it| match it {
                Row::Container { container, .. } => Some(container.clone()),
                _ => None,
            })
            .collect();
        let mut verbs = Vec::new();
        if let [Row::Group(group)] = rows.as_slice()
            && group.id.starts_with("planned:")
            && let Some(planned) = &self.planned
        {
            return self.project_verbs(planned, cx);
        }
        if let [Row::Group(group)] = rows.as_slice() {
            let project = group.id.strip_prefix("project:");
            let project =
                project.and_then(|name| snapshot.projects.iter().find(|it| it.name == name));
            let members: Vec<ContainerSummary> = match project {
                Some(project) => project.containers().into_iter().cloned().collect(),
                None if group.id == "others" => snapshot.loose.clone(),
                None => {
                    let id = group.id.strip_prefix("tests:").unwrap_or_default();
                    let session = snapshot.testcontainers.iter().find(|it| it.id == id);
                    session.map(|it| it.containers.clone()).unwrap_or_default()
                }
            };
            let up: Vec<_> =
                members.iter().filter(|it| it.container_state().is_up()).cloned().collect();
            let down: Vec<_> =
                members.iter().filter(|it| !it.container_state().is_up()).cloned().collect();
            if let Some(project) = project {
                verbs.extend(self.project_verbs(project, cx));
            }
            verbs.push(verb(
                "Restart",
                Some("r"),
                Does::Act(ContainerAction::Restart, members.clone()),
            ));
            let nothing_runs = up.is_empty().then_some("Nothing in it runs.");
            verbs.push(
                verb("Stop", None, Does::Act(ContainerAction::Stop, up)).refused(nothing_runs),
            );
            let all_run = down.is_empty().then_some("All of it runs.");
            verbs.push(
                verb("Start", None, Does::Act(ContainerAction::Start, down)).refused(all_run),
            );
            if let Some(project) = project {
                verbs
                    .push(verb("Down…", Some("D"), Does::Compose(project.clone(), "down")).apart());
                verbs.push(verb(
                    "Down and Remove Volumes…",
                    None,
                    Does::Compose(project.clone(), "down -v"),
                ));
            }
            return verbs;
        }
        if let Some(lead) = containers.first() {
            let count = containers.len();
            let is_up = lead.container_state().is_up();
            let (title, action) = if is_up {
                ("Stop", ContainerAction::Stop)
            } else {
                ("Start", ContainerAction::Start)
            };
            let targets: Vec<_> = containers
                .iter()
                .filter(|it| it.container_state().is_up() == is_up)
                .cloned()
                .collect();
            verbs.push(verb(
                several(targets.len(), title, title),
                Some("s"),
                Does::Act(action, targets),
            ));
            verbs.push(verb(
                several(count, "Restart", "Restart"),
                Some("r"),
                Does::Act(ContainerAction::Restart, containers.clone()),
            ));
            let paused = lead.container_state() == ContainerState::Paused;
            let (title, action, state) = if paused {
                ("Unpause", ContainerAction::Unpause, ContainerState::Paused)
            } else {
                ("Pause", ContainerAction::Pause, ContainerState::Running)
            };
            let targets: Vec<_> =
                containers.iter().filter(|it| it.container_state() == state).cloned().collect();
            let refused = targets.is_empty().then_some(NOT_RUNNING);
            verbs.push(verb(title, Some("p"), Does::Act(action, targets)).refused(refused));
            let running: Vec<_> =
                containers.iter().filter(|it| it.container_state().is_up()).cloned().collect();
            let refused = running.is_empty().then_some(NOT_RUNNING);
            verbs.push(
                verb(several(running.len(), "Kill…", "Kill"), None, Does::Kill(running))
                    .refused(refused),
            );
            let not_running = (lead.container_state() != ContainerState::Running)
                .then(|| format!("{} isn't running: a shell needs it running", lead.name()));
            let trouble = overterm_docker::attention::trouble(lead, None);
            let ask = verb("Ask an Agent Why…", Some("a"), Does::AskWhy(Box::new(lead.clone())));
            let fine = (containers.len() > 1)
                .then_some("One container at a time.")
                .or(trouble.is_none().then_some("Nothing went wrong with it: it isn't failing."));
            verbs.push(ask.refused(fine).apart());
            let here = verb("Shell", Some("e"), Does::ShellHere(Box::new(lead.clone())));
            verbs.push(here.refused(not_running.as_deref()).apart());
            let shell = verb("Shell in a Tab", None, Does::Type(Line::Shell));
            verbs.push(shell.refused(not_running.as_deref()));
            verbs.push(verb("Follow Logs in a Tab", Some("t"), Does::Type(Line::FollowLogs)));
            if let Some(title) = crate::database::has_client(lead) {
                let client = verb(title, Some("q"), Does::Client(Box::new(lead.clone())));
                verbs.push(client.refused(not_running.as_deref()));
            }
            if crate::database::is_database(lead) {
                let off = self.opens_database.is_none().then_some("The Database page is off.");
                let open = verb(
                    "Open in Database…",
                    Some("d"),
                    Does::OpenDatabase(Box::new(lead.clone())),
                );
                verbs.push(open.refused(off));
            }
            let one = (containers.len() > 1).then_some("One container at a time.");
            let settings = verb("Settings…", Some(","), Does::Settings(Box::new(lead.clone())));
            verbs.push(settings.refused(one).apart());
            verbs.push(verb("Rename…", None, Does::Rename(Box::new(lead.clone()))).refused(one));
            let save = verb("Save as Image…", None, Does::SaveAsImage(Box::new(lead.clone())));
            verbs.push(save.refused(one));
        }
        let images: Vec<ImageSummary> = rows
            .iter()
            .filter_map(|it| match it {
                Row::Image { image, .. } => Some(image.clone()),
                _ => None,
            })
            .collect();
        if let Some(lead) = images.first() {
            verbs.extend(self.image_verbs(lead, &images, cx));
        }
        if let [row] = rows.as_slice() {
            verbs.extend(self.read_verbs(row, cx));
        }
        let made = self.made(cx);
        let names: Vec<String> = rows.iter().map(|it| it.text(Col::Name, &made)).collect();
        let ids: Vec<String> = rows.iter().filter_map(id_of).collect();
        if !names.is_empty() {
            let title = if names.len() == 1 { "Copy Name" } else { "Copy Names" };
            verbs.push(verb(title, None, Does::Copy(names.join("\n"))).apart());
        }
        if !ids.is_empty() {
            let title = if ids.len() == 1 { "Copy ID" } else { "Copy IDs" };
            verbs.push(verb(title, None, Does::Copy(ids.join("\n"))));
        }
        if !rows.is_empty() {
            use overterm_database::export::Format;
            let picked: Vec<Name> = rows.iter().map(Row::name).collect();
            let one = if rows.len() == 1 { "Copy Row as" } else { "Copy Rows as" };
            verbs.push(
                verb(format!("{one} TSV"), None, Does::CopyRows(picked.clone(), Format::Tsv))
                    .apart(),
            );
            verbs.push(verb(format!("{one} CSV"), None, Does::CopyRows(picked, Format::Csv)));
            verbs.push(verb("Export List as CSV…", None, Does::ExportList));
        }
        if let Some(remove) = self.removal(&rows, cx) {
            verbs.push(remove.apart());
        }
        verbs
    }

    /// The list as it shows, its columns' titles first; `picked` rows only,
    /// or all.
    pub(crate) fn list_text(
        &self,
        picked: Option<&[Name]>,
        format: overterm_database::export::Format,
        cx: &App,
    ) -> String {
        let made = self.made(cx);
        let shown = &self.part().listing.columns;
        let columns: Vec<_> = (0..shown.len()).filter_map(|at| shown.get(at)).collect();
        let titles: Vec<String> = columns.iter().map(|it| it.title.to_string()).collect();
        let rows: Vec<Vec<String>> = self
            .rows()
            .iter()
            .filter(|it| !matches!(it, Row::Group(_)))
            .filter(|it| picked.is_none_or(|picked| picked.contains(&it.name())))
            .map(|row| columns.iter().map(|column| row.text(column.id, &made)).collect())
            .collect();
        overterm_database::export::list_text(format, &titles, &rows)
    }

    /// Export List as CSV…: where the person says.
    pub(crate) fn export_list(&mut self, cx: &mut Context<Self>) {
        let text = self.list_text(None, overterm_database::export::Format::Csv, cx);
        let name = format!("docker-{}.csv", self.section.title().to_lowercase().replace(' ', "-"));
        let downloads = self.hub.read(cx).home().map(|it| it.join("Downloads"));
        let folder = downloads.unwrap_or_else(std::env::temp_dir);
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |page, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let written = std::fs::write(&to, text);
            let _ = page.update(cx, |it, cx| {
                let said = match written {
                    Ok(()) => format!("Saved to {}.", to.display()),
                    Err(why) => format!("The list wasn't saved: {why}"),
                };
                it.refuse(said, cx);
            });
        })
        .detach();
    }

    /// A project's Up, on free ports or as written, its profiles, its watch.
    fn project_verbs(&self, project: &ComposeProject, cx: &Context<Self>) -> Vec<Verb> {
        use crate::compose::FreePorts;
        let mut verbs = vec![
            verb("Up in a Tab", Some("u"), Does::Up(project.clone(), FreePorts::Ask, Vec::new())),
            verb(
                "Up on Free Ports",
                Some("U"),
                Does::Up(project.clone(), FreePorts::Yes, Vec::new()),
            ),
            verb("Up as Written in a Tab", None, Does::UpWritten(project.clone())),
        ];
        let facts = self.facts_of(project, cx);
        let reading = "Compose is being asked what its files say.";
        let watch = verb("Watch in a Tab", Some("w"), Does::Watch(project.clone()));
        verbs.push(match &facts {
            None => watch.refused(Some(reading)),
            Some(facts) if facts.watched.is_empty() => {
                let why = facts.problem.as_ref().map_or_else(
                    || "No service of it has a develop.watch.".to_owned(),
                    |it| format!("Compose couldn't read its files: {it}"),
                );
                Verb { refused: Some(why), ..watch }
            }
            Some(_) => watch,
        });
        if let Some(facts) = &facts {
            for profile in &facts.profiles {
                let title = format!("Up With Profile “{profile}”");
                let does = Does::Up(project.clone(), FreePorts::Ask, vec![profile.clone()]);
                verbs.push(verb(title, None, does));
            }
        }
        if self.has_own_ports(project, cx) {
            verbs.push(
                verb("Back to the File's Ports…", None, Does::ForgetPorts(project.clone())).apart(),
            );
        }
        verbs
    }

    /// A build's, a model's, an Apple container's.
    fn read_verbs(&self, row: &Row, cx: &Context<Self>) -> Vec<Verb> {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let prefix = commands::prefix(endpoint.as_ref());
        match row {
            Row::Build(build) => {
                let line = commands::build_log(build, endpoint.as_ref());
                vec![verb("Follow Log in a Tab", Some("t"), Does::Typed(line))]
            }
            Row::Model { model, .. } => {
                let line =
                    format!("{prefix}docker model run {}", commands::quote(&model.reference()));
                let mut verbs = vec![verb("Run in a Tab", None, Does::Typed(line))];
                if let Some((inside, here)) = self.model_endpoints() {
                    verbs.push(
                        verb("Copy Endpoint", None, Does::Copy(here.unwrap_or(inside))).apart(),
                    );
                }
                let remove =
                    Does::RemoveModel { id: model.id.clone(), reference: model.reference() };
                verbs.push(verb("Remove…", Some("⌫"), remove).apart());
                verbs
            }
            Row::Apple(container) => {
                let Some(tool) = self.apple_tool(cx) else { return Vec::new() };
                let tool = tool.to_string_lossy().into_owned();
                let id = container.id.clone();
                let is_up = container.state.is_up();
                let (title, word) = if is_up { ("Stop", "stop") } else { ("Start", "start") };
                let not_running = (!is_up).then_some(NOT_RUNNING);
                vec![
                    verb(title, Some("s"), Does::Apple(word, id.clone())),
                    verb("Kill…", None, Does::Apple("kill", id.clone())).refused(not_running),
                    verb(
                        "Shell in a Tab",
                        Some("e"),
                        Does::Typed(apple::commands::shell(&tool, &id)),
                    )
                    .refused(not_running)
                    .apart(),
                    verb(
                        "Follow Logs in a Tab",
                        Some("t"),
                        Does::Typed(apple::commands::follow_logs(&tool, &id)),
                    ),
                    verb("Remove…", Some("⌫"), Does::AppleRemove(id)).apart(),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// An image's: its registry's update, Check for Updates, Docker Scout.
    fn image_verbs(&self, image: &ImageSummary, targets: &[ImageSummary], cx: &App) -> Vec<Verb> {
        let hub = self.hub.read(cx);
        let mut verbs = Vec::new();
        let Some(name) = image.tags().into_iter().next() else { return verbs };
        let newer =
            image.tags().into_iter().any(|it| hub.updates.state(&it) == UpdateState::Available);
        if newer {
            verbs.push(verb("Pull Update in a Tab", None, Does::PullUpdates(targets.to_vec())));
        } else {
            verbs.push(verb("Pull Again in a Tab", None, Does::PullAgain(name.clone())));
        }
        // Over the network, so only when asked: a tag built or tagged here
        // has no registry to ask.
        if hub.is_checking() {
            verbs.push(verb("Stop Checking for Updates", None, Does::StopChecking));
        } else {
            let check = verb("Check for Updates", Some("C"), Does::CheckUpdates(targets.to_vec()));
            verbs.push(check.refused(hub.updates.uncheckable(image)));
        }
        if hub.has_scout() {
            let scanning = hub.scans.is_scanning(&image.id).then_some("Scanning…");
            let scan = verb("Scan for Vulnerabilities", None, Does::Scan(Box::new(image.clone())));
            verbs.push(scan.refused(scanning).apart());
            for (title, word) in [
                ("Quickview in a Tab", "quickview"),
                ("Vulnerabilities in a Tab", "cves"),
                ("Base Image Updates in a Tab", "recommendations"),
            ] {
                verbs.push(verb(title, None, Does::ScoutInTab(word, name.clone())));
            }
        }
        verbs
    }

    /// Remove…, with why not where it can't.
    fn removal(&self, rows: &[Row], cx: &App) -> Option<Verb> {
        let snapshot = &self.hub.read(cx).snapshot;
        let mut names = Vec::new();
        let mut refusal = None;
        for row in rows {
            let why = match row {
                Row::Group(_) | Row::Build(_) | Row::Model { .. } | Row::Apple(_) => continue,
                Row::Container { .. } => None,
                Row::Image { image, .. } => {
                    let in_use = snapshot.containers.iter().any(|it| {
                        it.image_id.as_deref() == Some(image.id.as_str())
                            && it.container_state().is_up()
                    });
                    in_use.then_some("A running container uses it.")
                }
                Row::Volume { users, .. } => (*users > 0).then_some("A container mounts it."),
                Row::Network { network, .. } if network.is_built_in() => {
                    Some("It is Docker's own.")
                }
                Row::Network { members, .. } => (*members > 0).then_some("Containers are on it."),
            };
            match why {
                Some(why) => refusal = refusal.or(Some(why)),
                None => names.push(row.name()),
            }
        }
        if names.is_empty() && refusal.is_none() {
            return None;
        }
        let count = names.len();
        let title = match count {
            0 | 1 => "Remove…".to_owned(),
            _ => format!("Remove {count}…"),
        };
        let refused = names.is_empty().then_some(refusal).flatten();
        Some(verb(title, Some("⌫"), Does::Remove(names)).refused(refused))
    }

    /// A verb's key: whether it was one.
    pub(crate) fn verb_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keystroke = &event.keystroke;
        let removes =
            matches!(&*keystroke.key, "backspace" | "delete") && !keystroke.modifiers.modified();
        let sign = if removes { Some("⌫") } else { typed(event) };
        let Some(sign) = sign.filter(|it| KEYS_OF_THE_ROW.iter().any(|(key, _)| key == it)) else {
            return false;
        };
        let mut chosen = overterm_resource_list::chosen_names(self);
        if chosen.is_empty()
            && let Some(opened) = self.opened.clone()
        {
            chosen.push(opened);
        }
        let verbs = self.verbs(&chosen, cx);
        let Some(verb) = verbs.into_iter().find(|it| it.key == Some(sign)) else {
            let words = match sign {
                "u" | "U" | "w" | "D" => format!("{sign} is a compose project's: select its row"),
                "⌫" => "Nothing selected can be removed".into(),
                _ => format!("{sign} is a container's: select one"),
            };
            self.refuse(words, cx);
            return true;
        };
        if let Some(why) = verb.refused {
            self.refuse(why, cx);
            return true;
        }
        self.run(verb.does, window, cx);
        true
    }

    /// The menu of the chosen rows, in their order.
    pub(crate) fn verbs_menu(&self, chosen: &[Name], cx: &Context<Self>) -> Vec<Entry> {
        self.menu_of(self.verbs(chosen, cx), cx)
    }

    /// Those verbs as a menu, each run here.
    pub(crate) fn menu_of(&self, verbs: Vec<Verb>, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let mut entries = Vec::new();
        for verb in verbs {
            if verb.apart && !entries.is_empty() {
                entries.push(Entry::Line);
            }
            let (page, does) = (page.clone(), verb.does.clone());
            let item = MenuItem::new(verb.title, move |window, cx| {
                let does = does.clone();
                let _ = page.update(cx, |it, cx| it.run(does, window, cx));
            });
            let key = verb.key.map(str::to_owned);
            entries.push(item.key(key).refused(verb.refused.map(SharedString::from)).into());
        }
        entries
    }

    /// Done, or asked first.
    pub(crate) fn run(&mut self, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        self.said = None;
        let writes_inside = match &does {
            Does::ShellHere(container) | Does::Client(container) => Some(container.name()),
            Does::Type(Line::Shell) => self.lead_container(cx).map(|it| it.name()),
            _ => None,
        };
        if let Some(name) = writes_inside {
            let what =
                if matches!(does, Does::Client(_)) { "Open its client" } else { "Open a shell" };
            let (title, detail) = self.exec_words(what, &name, cx);
            let go =
                move |it: &mut DockerPage, window: &mut Window, cx: &mut Context<DockerPage>| {
                    it.does_now(does, window, cx);
                };
            return self.guarded(Write::Exec, (title, detail, "Open"), go, window, cx);
        }
        let read_only_first = matches!(
            does,
            Does::Settings(_)
                | Does::Rename(_)
                | Does::SaveAsImage(_)
                | Does::Up(..)
                | Does::UpWritten(_)
                | Does::Watch(_)
                | Does::ForgetPorts(_)
                | Does::Apple(..)
                | Does::AppleRemove(_)
        );
        if read_only_first && self.refused_read_only(cx) {
            return;
        }
        if let Does::Act(action, containers) = &does
            && !containers.is_empty()
        {
            let subject = match containers.as_slice() {
                [one] => format!("“{}”", one.name()),
                all => format!("{} containers", all.len()),
            };
            let verb = capital(action.word());
            let write = Write::of(*action);
            let (title, detail) = self.guarded_words(&verb, &subject, cx);
            let go =
                move |it: &mut DockerPage, window: &mut Window, cx: &mut Context<DockerPage>| {
                    it.does_now(does, window, cx);
                };
            return self.guarded(write, (title, detail, verb.as_str()), go, window, cx);
        }
        if matches!(does, Does::PullUpdates(_) | Does::PullAgain(_)) {
            let (title, detail) = self.guarded_words("Pull", "the images", cx);
            let go =
                move |it: &mut DockerPage, window: &mut Window, cx: &mut Context<DockerPage>| {
                    it.does_now(does, window, cx);
                };
            return self.guarded(Write::Change, (title, detail, "Pull"), go, window, cx);
        }
        self.does_now(does, window, cx);
    }

    /// Done now, the engine's questions asked already.
    fn does_now(&mut self, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        match does {
            Does::Act(action, containers) => self.act(action, containers, cx),
            Does::Kill(containers) => self.ask_kill(containers, window, cx),
            Does::Remove(names) => self.ask_remove(names, window, cx),
            Does::Type(line) => self.type_for(line, window, cx),
            Does::ShellHere(container) => self.open_shell_here(&container, window, cx),
            Does::Settings(container) => self.edit_settings(*container, window, cx),
            Does::Rename(container) => self.ask_rename(*container, window, cx),
            Does::SaveAsImage(container) => self.ask_save_as_image(*container, window, cx),
            Does::Compose(project, verb) => self.compose(project, verb, window, cx),
            Does::Up(project, free, profiles) => {
                let request = crate::compose::UpRequest { services: Vec::new(), profiles, free };
                self.start_up(project, request, window, cx);
            }
            Does::UpWritten(project) => {
                let setup = self.up_setup(&project, cx);
                let request = crate::compose::UpRequest::plain(crate::compose::FreePorts::Ask);
                self.run_written(&project, setup.as_ref(), &request, window, cx);
            }
            Does::Watch(project) => self.watch(&project, window, cx),
            Does::ForgetPorts(project) => self.ask_forget_ports(&project, window, cx),
            Does::Copy(text) => {
                let _ = self.window.update(cx, |it, cx| it.copy(text, cx));
            }
            Does::Scan(image) => self.scan_image(&image, cx),
            Does::ScoutInTab(verb, name) => self.scout_in_a_tab(verb, &name, window, cx),
            Does::CheckUpdates(images) => self.check_images(&images, cx),
            Does::StopChecking => self.hub.update(cx, |it, cx| it.cancel_check(cx)),
            Does::PullUpdates(images) => self.pull_updates(&images, window, cx),
            Does::PullAgain(name) => self.pull_again(&name, window, cx),
            Does::Typed(line) => self.type_line(Typed { line, folder: None }, window, cx),
            Does::TypedIn(typed) => self.type_line(typed, window, cx),
            Does::Client(container) => self.open_client(*container, window, cx),
            Does::OpenDatabase(container) => self.open_in_database(*container, window, cx),
            Does::Apple("kill", id) => self.ask_apple("kill", id, window, cx),
            Does::Apple(word, id) => self.apple_act(word, id, cx),
            Does::AppleRemove(id) => self.ask_apple("delete", id, window, cx),
            Does::CopyRows(picked, format) => {
                let text = self.list_text(Some(&picked), format, cx);
                let _ = self.window.update(cx, |it, cx| it.copy(text, cx));
            }
            Does::ExportList => self.export_list(cx),
            Does::AskWhy(container) => self.ask_why(*container, window, cx),
            Does::RemoveModel { id, reference } => self.ask_remove_model(id, reference, window, cx),
            Does::Service(project, service, verb) => {
                self.service_compose(&project, &service, verb, window, cx);
            }
            Does::ShowLogs(project, service) => self.show_service_logs(&project, service, cx),
        }
        cx.notify();
    }

    /// Where a question says it reaches.
    pub(crate) fn scope(&self, cx: &App) -> Option<SharedString> {
        let snapshot = &self.hub.read(cx).snapshot;
        let endpoint = snapshot.endpoint.as_ref()?;
        Some(endpoint.confirmation_scope(snapshot.runtime).into())
    }

    /// Asked over the window, as `write` is asked on this engine; `then` on a
    /// yes. A read-only engine refuses it before anything is asked.
    pub(crate) fn ask(
        &mut self,
        write: Option<overterm_docker::engines::Write>,
        asks: Confirmation,
        then: impl FnOnce(&mut DockerPage, &mut Window, &mut Context<DockerPage>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asks = match write.map(|write| self.fenced(write, asks.clone(), cx)) {
            Some(Err(why)) => {
                self.problem = Some(why);
                return cx.notify();
            }
            Some(Ok(fenced)) => fenced,
            None => asks,
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |it, cx| then(it, window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Each container's action, off the interface's thread; what the engine
    /// refused said over the list.
    pub(crate) fn act(
        &mut self,
        action: ContainerAction,
        containers: Vec<ContainerSummary>,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.hub.read(cx).model().cloned() else { return };
        let word = action.word();
        let jobs: Vec<(Name, String, String)> = containers
            .into_iter()
            .map(|it| (Name::Container(it.id.clone()), it.id.clone(), it.name()))
            .collect();
        self.work(
            jobs,
            move |id| model.perform(action, id),
            move |name| format!("{} {name}", capital(word)),
            cx,
        );
    }

    /// `jobs` — a row, the id the engine knows, its name — each done by
    /// `does` on a thread of the executor's, the row busy meanwhile.
    fn work(
        &mut self,
        jobs: Vec<(Name, String, String)>,
        does: impl Fn(&str) -> Result<(), DockerError> + Send + 'static,
        said: impl Fn(&str) -> String + 'static,
        cx: &mut Context<Self>,
    ) {
        if jobs.is_empty() {
            return;
        }
        let names: HashSet<Name> = jobs.iter().map(|it| it.0.clone()).collect();
        self.busy.extend(names.iter().cloned());
        let asked: Vec<(String, String)> =
            jobs.iter().map(|it| (it.1.clone(), it.2.clone())).collect();
        let done = cx.background_spawn(async move {
            asked.into_iter().map(|(id, name)| (name, does(&id))).collect::<Vec<_>>()
        });
        cx.spawn(async move |page, cx| {
            let done = done.await;
            let _ = page.update(cx, |it, cx| {
                it.busy.retain(|name| !names.contains(name));
                let failed =
                    done.into_iter().find_map(|(name, done)| done.err().map(|it| (name, it)));
                if let Some((name, error)) = failed {
                    it.problem = Some(format!("{}: {}", said(&name), error.message));
                }
                it.make(cx);
            });
        })
        .detach();
    }

    fn ask_kill(
        &mut self,
        containers: Vec<ContainerSummary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if containers.is_empty() {
            return;
        }
        let title = match containers.as_slice() {
            [one] => format!("Kill “{}”?", one.name()),
            all => format!("Kill {} containers?", all.len()),
        };
        let asks = Confirmation {
            title: title.into(),
            scope: self.scope(cx),
            lines: vec![
                "Ends it at once with SIGKILL, without the ten seconds a stop waits.".into(),
            ],
            button: "Kill".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.ask(
            Some(Write::Stop),
            asks,
            move |it, _, cx| it.act(ContainerAction::Kill, containers, cx),
            window,
            cx,
        );
    }

    fn ask_remove(&mut self, names: Vec<Name>, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.chosen_rows(&names);
        let Some(first) = rows.first() else { return };
        let made = self.made(cx);
        let count = rows.len();
        let named = first.text(Col::Name, &made);
        let (title, line) = match first {
            Row::Container { .. } => {
                let running = rows.iter().any(|it| {
                    matches!(it, Row::Container { container, .. } if container.container_state().is_up())
                });
                let title = if count == 1 { format!("Remove “{named}”?") } else { format!("Remove {count} containers?") };
                let line = format!("{}Their volumes stay.", if running { "Running ones are stopped first. " } else { "" });
                (title, line)
            }
            Row::Image { .. } => (
                if count == 1 { format!("Remove “{named}”?") } else { format!("Remove {count} images?") },
                "Their layers go unless another image shares them. An image is pulled or built again when it is next needed.".to_owned(),
            ),
            Row::Volume { .. } => (
                if count == 1 { format!("Remove the volume “{named}”?") } else { format!("Remove {count} volumes?") },
                "Their data is deleted, and can't be brought back.".to_owned(),
            ),
            Row::Network { .. } => (
                if count == 1 { format!("Remove the network “{named}”?") } else { format!("Remove {count} networks?") },
                "Nothing is on them. Compose makes its own again at the next up.".to_owned(),
            ),
            Row::Group(_) | Row::Build(_) | Row::Model { .. } | Row::Apple(_) => return,
        };
        let asks = Confirmation {
            title: title.into(),
            scope: self.scope(cx),
            is_grave: true,
            lines: vec![line.into()],
            button: "Remove".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.ask(Some(Write::Remove), asks, move |it, _, cx| it.remove(rows, cx), window, cx);
    }

    /// The yes to a removal: each through the engine, the list read again.
    fn remove(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let (Some(model), Some(engine)) = (hub.model().cloned(), hub.engine()) else { return };
        let used: HashSet<String> =
            hub.snapshot.containers.iter().filter_map(|it| it.image_id.clone()).collect();
        let made = self.made(cx);
        let mut jobs = Vec::new();
        let mut kinds = Vec::new();
        for row in &rows {
            let name = row.name();
            let said = row.text(Col::Name, &made);
            let job = match row {
                Row::Container { container, .. } => Job::Container(container.id.clone()),
                Row::Image { image, .. } => Job::Image(image.id.clone(), used.contains(&image.id)),
                Row::Volume { volume, .. } => Job::Volume(volume.name.clone()),
                Row::Network { network, .. } => Job::Network(network.id.clone()),
                Row::Group(_) | Row::Build(_) | Row::Model { .. } | Row::Apple(_) => continue,
            };
            kinds.push(job.resource());
            jobs.push((name, job, said));
        }
        let ids: Vec<(Name, String, String)> = jobs
            .iter()
            .enumerate()
            .map(|(at, it)| (it.0.clone(), at.to_string(), it.2.clone()))
            .collect();
        let jobs: Vec<Job> = jobs.into_iter().map(|it| it.1).collect();
        let loads: HashSet<Resource> = kinds.into_iter().flatten().collect();
        self.work(
            ids,
            move |at| {
                let job = &jobs[at.parse::<usize>().unwrap_or(0)];
                let done = job.run(&model, &engine);
                for resource in &loads {
                    model.load(*resource);
                }
                done
            },
            |name| format!("Remove {name}"),
            cx,
        );
        let gone: HashSet<Name> = rows.iter().map(Row::name).collect();
        self.part_mut().listing.chosen.keep(|it| !gone.contains(it));
        if self.opened.as_ref().is_some_and(|it| gone.contains(it)) {
            self.close_detail(cx);
        }
    }

    /// A project's up, typed for Return; its down asked first.
    fn compose(
        &mut self,
        project: ComposeProject,
        verb: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let line = commands::compose(&project, verb, &[], &[], endpoint.as_ref(), None);
        let typed = Typed { line, folder: project.working_dir.clone().map(Into::into) };
        if verb != "down" && verb != "down -v" {
            if self.refused_read_only(cx) {
                return;
            }
            return self.type_line(typed, window, cx);
        }
        // Its volumes named, with their sizes, staying or going (DOCK-G4):
        // read now when nothing has read them yet.
        let removing = verb == "down -v";
        let hub = self.hub.read(cx);
        let listed = hub.snapshot.disk_usage.is_some() || !hub.snapshot.volumes.is_empty();
        let volumes = compose_down::volumes(&project.name, &hub.snapshot.volumes);
        if !listed && let Some(model) = hub.model() {
            model.load(Resource::Volumes);
        }
        let (title, button) = if removing {
            (format!("Take “{}” down and remove its volumes?", project.name), "Down and Remove")
        } else {
            (format!("Down “{}”?", project.name), "Down")
        };
        let asks = Confirmation {
            title: title.into(),
            scope: self.scope(cx),
            lines: vec![
                compose_down::detail(removing, &volumes, listed).into(),
                format!("It runs in a terminal tab: {}", typed.line).into(),
            ],
            button: button.into(),
            is_destructive: true,
            is_grave: removing,
            ..Confirmation::default()
        };
        self.ask(
            Some(Write::Down),
            asks,
            move |it, window, cx| it.type_line(typed, window, cx),
            window,
            cx,
        );
    }

    /// Typed once this page's update is over: the new tab tells the panels
    /// what shows, this page's among them, which a question's answer reaches
    /// from inside it (Down's yes took the app down so).
    pub(crate) fn type_line(&mut self, typed: Typed, window: &mut Window, cx: &mut Context<Self>) {
        let (types, workspace) = (self.types.clone(), self.window.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| types(it, typed, window, cx));
        });
    }

    /// The container that leads the selection, or the detail's.
    pub(crate) fn lead_container(&self, cx: &App) -> Option<ContainerSummary> {
        let lead = self.part().listing.chosen.lead().cloned().or_else(|| self.opened.clone());
        let Some(Name::Container(id)) = lead else { return None };
        self.hub.read(cx).snapshot.containers.iter().find(|it| it.id == id).cloned()
    }

    /// A shell in the container, or its log followed, typed into a new tab for
    /// the person to run: the page runs no `docker` itself.
    pub(crate) fn type_for(&mut self, line: Line, window: &mut Window, cx: &mut Context<Self>) {
        let Some(container) = self.lead_container(cx) else {
            let sign = if line == Line::Shell { "e" } else { "t" };
            return self.refuse(format!("{sign} is a container's: select one"), cx);
        };
        if line == Line::Shell && container.container_state() != ContainerState::Running {
            return self.refuse(
                format!("{} isn't running: a shell needs it running", container.name()),
                cx,
            );
        }
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let words = match line {
            Line::Shell => commands::shell(&container, endpoint.as_ref()),
            Line::FollowLogs => commands::follow_logs(&container, endpoint.as_ref()),
        };
        let folder = container.compose_working_dir().map(std::path::PathBuf::from);
        self.type_line(Typed { line: words, folder }, window, cx);
    }

    /// Copy, as ⌘C has it: the chosen rows' names.
    pub(crate) fn copy_chosen(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let made = self.made(cx);
        let names: Vec<String> = overterm_resource_list::chosen_names(self)
            .iter()
            .filter_map(|name| self.rows().iter().find(|it| it.name() == *name))
            .map(|it| it.text(Col::Name, &made))
            .collect();
        if !names.is_empty() {
            let _ = self.window.update(cx, |it, cx| it.copy(names.join("\n"), cx));
        }
    }
}

/// One removal, as the engine is asked for it.
enum Job {
    Container(String),
    /// Forced where a stopped container still uses it.
    Image(String, bool),
    Volume(String),
    Network(String),
}

impl Job {
    fn resource(&self) -> Option<Resource> {
        match self {
            Job::Container(_) => None,
            Job::Image(..) => Some(Resource::Images),
            Job::Volume(_) => Some(Resource::Volumes),
            Job::Network(_) => Some(Resource::Networks),
        }
    }

    fn run(
        &self,
        model: &overterm_docker::model::DockerModel,
        engine: &overterm_docker::engine::Engine,
    ) -> Result<(), DockerError> {
        use futures::executor::block_on;
        match self {
            // Running ones stopped first, as `docker rm -f`.
            Job::Container(id) => model.remove(id, true, false),
            Job::Image(id, force) => block_on(engine.remove_image(id, *force)),
            Job::Volume(name) => block_on(engine.remove_volume(name, false)),
            Job::Network(id) => block_on(engine.remove_network(id)),
        }
    }
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn id_of(row: &Row) -> Option<String> {
    match row {
        Row::Group(_) => None,
        Row::Container { container, .. } => Some(container.id.clone()),
        Row::Image { image, .. } => Some(image.id.clone()),
        Row::Volume { volume, .. } => Some(volume.name.clone()),
        Row::Network { network, .. } => Some(network.id.clone()),
        Row::Build(build) => Some(build.short_ref()),
        Row::Model { model, .. } => Some(model.id.clone()),
        Row::Apple(container) => Some(container.id.clone()),
    }
}
