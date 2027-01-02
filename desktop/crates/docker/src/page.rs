//! One window's page: which section it shows, what the person made of each,
//! and what it asks of the app's Docker for that.
//!
//! - **It reads only while it is on screen.** Shown, it starts the engine's
//!   list; on Containers it has the use read too; on Images, Volumes or
//!   Networks that list. Hidden, it lets all of it go and keeps its rows for
//!   when it comes back.
//! - **Every verb that changes something asks first.**

use std::collections::HashSet;

use gpui::{
    Context, Entity, FocusHandle, Focusable as _, Subscription, WeakEntity, Window, prelude::*,
};
use overterm_docker::compose::ComposeProject;
use overterm_field::{Field, FieldEvent, here};
use overterm_resource_list::{Bar, Detail, Listing};
use overterm_window::{ChromeTheme, Workspace};

use crate::hub::Docker;
use crate::panel::{Shells, Types};
use crate::rows::{self, Col, Made, Name, Row, Section};

/// What a section's list is, as the person made it.
pub struct Part {
    pub listing: Listing<Name, Col>,
    /// Typed in one section, it stays there: another section's list is never
    /// emptied by words it reads otherwise.
    pub filter: String,
    pub rows: Vec<Row>,
}

/// The detail's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Logs,
    Terminal,
    Files,
    Inspect,
    Events,
    /// An image's: what Docker Scout found in it.
    Vulnerabilities,
    /// A compose project's: each service, its verbs and its containers.
    Services,
    /// A compose project's: its services as a graph of what waits for what.
    Graph,
}

impl Tab {
    /// Whether what `name` is has this tab: a container all but
    /// Vulnerabilities, Services and Graph, an image Overview and
    /// Vulnerabilities, a compose project Logs, Services, Graph and Events —
    /// before it runs Services alone —, the rest Overview.
    pub fn is_of(self, name: &Name) -> bool {
        match name {
            Name::Container(_) => {
                !matches!(self, Tab::Vulnerabilities | Tab::Services | Tab::Graph)
            }
            Name::Image(_) => matches!(self, Tab::Overview | Tab::Vulnerabilities),
            Name::Group(_) => match project_of(name) {
                Some((_, true)) => self == Tab::Services,
                Some((_, false)) => {
                    matches!(self, Tab::Logs | Tab::Services | Tab::Graph | Tab::Events)
                }
                None => false,
            },
            _ => self == Tab::Overview,
        }
    }

    /// The tab a detail of `name` opens on when the one shown isn't its: a
    /// project's merged logs, a plan's services, else Overview.
    pub fn first_of(name: &Name) -> Tab {
        match project_of(name) {
            Some((_, false)) => Tab::Logs,
            Some((_, true)) => Tab::Services,
            None => Tab::Overview,
        }
    }
}

/// A compose project's heading, by its name: the project's, and whether it is
/// the checkout's stack before it runs. A test run's or the others' is none.
pub fn project_of(name: &Name) -> Option<(&str, bool)> {
    let Name::Group(id) = name else { return None };
    if let Some(project) = id.strip_prefix("project:") {
        return Some((project, false));
    }
    id.strip_prefix("planned:").map(|it| (it, true))
}

pub struct DockerPage {
    pub hub: Entity<Docker>,
    pub window: WeakEntity<Workspace>,
    pub types: Types,
    pub open_shell: Shells,
    /// The containers' shells, by container id: kept through another
    /// container, another tab, the page hidden.
    pub shells: std::collections::HashMap<String, crate::terminal::Shell>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,
    pub is_shown: bool,
    pub section: Section,
    pub parts: [Part; Section::ALL.len()],
    /// The groups whose containers are folded away, by their ids.
    pub folded: HashSet<String>,
    /// What the detail is of.
    pub opened: Option<Name>,
    pub tab: Tab,
    pub pane: Detail,
    /// What the last key came to, until the next.
    pub said: Option<String>,
    pub shows_keys: bool,
    /// `:`, while it is asked for.
    pub bar: Option<(Entity<Bar<Section>>, Subscription)>,
    /// A verb on its way, by the row it is about: it says so, and waits.
    pub busy: HashSet<Name>,
    /// What the engine refused last, until it is put away.
    pub problem: Option<String>,
    pub logs: crate::logs::Logs,
    pub inspect: crate::inspect::Inspect,
    pub files: crate::files::Files,
    pub scout: crate::scout::Scout,
    /// What each project's files say, by its name, once Compose was asked.
    pub facts: std::collections::HashMap<String, overterm_docker::facts::ComposeFacts>,
    /// The projects whose files are being read.
    pub facts_reading: std::cell::RefCell<HashSet<String>>,
    /// Each project's files as they were when read, and when last looked at.
    pub facts_stamps: std::cell::RefCell<
        std::collections::HashMap<
            String,
            (Option<overterm_docker::facts::Stamp>, std::time::Instant),
        >,
    >,
    /// The services' images older than their code, as found.
    pub stale: crate::stale::Stale,
    /// Where the tab in front is.
    pub front_folder: Option<std::path::PathBuf>,
    /// Its checkout's stack before it runs, as Compose read its files.
    pub planned: Option<overterm_docker::compose::ComposeProject>,
    /// What Compose said when it couldn't read them.
    pub plan_problem: Option<String>,
    pub plan_task: Option<gpui::Task<()>>,
    /// What the page reads itself: builds, models, Apple's containers.
    pub extra: crate::sections::Extra,
    /// A sheet asking for words: settings, a new name.
    pub asked: Option<crate::change::Asked>,
    /// The keyboard back on the list at the next frame: a sheet went.
    pub wants_focus: bool,
    /// The right slot's: the detail alone, of what the rail's panel picked.
    pub alone: bool,
    /// The rail's panel, which reads what this one has, is on screen.
    pub rail_shown: bool,
    /// The front tab's checkout, once its stack was looked for.
    pub checkout: Option<std::path::PathBuf>,
    /// Its repository's worktrees, while the rail shows and there are two or
    /// more; and which of them has a compose file, by path.
    pub worktrees: Vec<overterm_docker::worktree_stacks::Worktree>,
    pub with_compose: HashSet<String>,
    /// The Database page's form, where `d` leads.
    pub opens_database: Option<crate::database::OpensDatabase>,
    /// An image that another page asked for: its name, and its digest there.
    pub(crate) wanted_image: Option<(String, Option<String>)>,
    _hears: [Subscription; 4],
}

impl DockerPage {
    pub fn new(
        hub: Entity<Docker>,
        workspace: WeakEntity<Workspace>,
        types: Types,
        open_shell: Shells,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter", cx));
        let own = cx.entity_id();
        // A window that is closed asks for nothing more.
        cx.on_release(move |this, cx| {
            this.hub.update(cx, |it, cx| it.show(own, false, cx));
        })
        .detach();
        let logs = crate::logs::Logs::new(workspace.clone(), window, cx);
        let inspect = crate::inspect::Inspect::new(cx);
        let scout = crate::scout::Scout::new(cx);
        let _hears = [
            cx.observe(&hub, |this, _, cx| this.make(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
            here::subscribe(&inspect.find, window, cx, Self::inspect_find_said),
            here::subscribe(&scout.find, window, cx, Self::scout_find_said),
        ];
        let part = |section| Part {
            listing: Listing::new(rows::columns(section)),
            filter: String::new(),
            rows: Vec::new(),
        };
        let mut parts = Section::ALL.map(part);
        parts[0].listing.has_folds = true;
        Self {
            hub,
            window: workspace,
            types,
            open_shell,
            shells: std::collections::HashMap::new(),
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            section: Section::Containers,
            parts,
            folded: HashSet::new(),
            opened: None,
            tab: Tab::Overview,
            pane: Detail::default(),
            said: None,
            shows_keys: false,
            bar: None,
            busy: HashSet::new(),
            problem: None,
            logs,
            inspect,
            files: crate::files::Files::default(),
            scout,
            facts: std::collections::HashMap::new(),
            facts_reading: std::cell::RefCell::default(),
            facts_stamps: std::cell::RefCell::default(),
            stale: crate::stale::Stale::default(),
            front_folder: None,
            planned: None,
            plan_problem: None,
            plan_task: None,
            extra: crate::sections::Extra::default(),
            asked: None,
            wants_focus: false,
            alone: false,
            rail_shown: false,
            checkout: None,
            worktrees: Vec::new(),
            with_compose: HashSet::new(),
            opens_database: None,
            wanted_image: None,
            _hears,
        }
    }

    pub fn part(&self) -> &Part {
        &self.parts[self.section as usize]
    }

    pub fn part_mut(&mut self) -> &mut Part {
        &mut self.parts[self.section as usize]
    }

    pub fn rows(&self) -> &[Row] {
        &self.part().rows
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        self.wants(cx);
        if !is_shown {
            self.logs.stop(cx);
            if !self.rail_shown {
                self.plan_task = None;
            }
        } else {
            self.follow_logs(cx);
            self.read_plan(cx);
        }
        self.make(cx);
    }

    /// The rail's panel came on screen, or went: it reads the engine's list
    /// and the checkout's stack through this one.
    pub fn set_rail_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.rail_shown == is_shown {
            return;
        }
        self.rail_shown = is_shown;
        self.wants(cx);
        if is_shown {
            self.read_plan(cx);
        } else if !self.is_shown {
            self.plan_task = None;
        }
        self.make(cx);
    }

    /// Whether anything of it is on screen: the page, the slot or the rail.
    pub fn reads(&self) -> bool {
        self.is_shown || self.rail_shown
    }

    /// What the app's Docker is asked for by this page now.
    fn wants(&mut self, cx: &mut Context<Self>) {
        self.read_section(cx);
        let (own, shown, section) = (cx.entity_id(), self.reads(), self.section);
        let reads_use = self.is_shown && section == Section::Containers;
        self.hub.update(cx, |it, cx| {
            it.show(own, shown, cx);
            if shown {
                it.read_use(own, reads_use);
                it.want(own, section.resource());
            }
        });
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        self.logs.pane.update(cx, |it, cx| it.apply(theme, cx));
        if let Some((bar, _)) = &self.bar {
            bar.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    /// The rows again, from what the app's Docker holds now.
    pub fn make(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let made = Made {
            usages: hub.usages.clone(),
            remote_host: hub.snapshot.published_host.clone(),
            planned: self.planned.clone(),
            builds: self.extra.builds.clone(),
            models: self.extra.models.clone(),
            apple: self.extra.apple.clone(),
        };
        let section = self.section;
        let part = &self.parts[section as usize];
        let rows = rows::make(
            section,
            &hub.snapshot,
            &part.filter,
            &self.folded,
            part.listing.sort,
            &made,
        );
        let part = &mut self.parts[section as usize];
        let names: HashSet<Name> = rows.iter().map(Row::name).collect();
        part.listing.chosen.keep(|it| names.contains(it));
        part.rows = rows;
        self.prune_shells(cx);
        self.find_wanted(cx);
        // A project's services that start are followed too.
        if self.opened.as_ref().is_some_and(|it| project_of(it).is_some()) {
            self.follow_logs(cx);
        }
        // A container that is gone takes its detail with it.
        if let Some(opened) = &self.opened
            && self.section_of(opened) == Some(section)
            && !names.contains(opened)
            && !self.is_listed(opened, cx)
        {
            self.opened = None;
            self.logs.stop(cx);
        }
        cx.notify();
    }

    fn section_of(&self, name: &Name) -> Option<Section> {
        match name {
            Name::Group(_) | Name::Container(_) => Some(Section::Containers),
            Name::Image(_) => Some(Section::Images),
            Name::Volume(_) => Some(Section::Volumes),
            Name::Network(_) => Some(Section::Networks),
            Name::Build(_) => Some(Section::Builds),
            Name::Model(_) => Some(Section::Models),
            Name::Apple(_) => Some(Section::Apple),
        }
    }

    /// Still there, though a filter or a fold hides it.
    fn is_listed(&self, name: &Name, cx: &Context<Self>) -> bool {
        let snapshot = &self.hub.read(cx).snapshot;
        match name {
            Name::Container(id) => snapshot.containers.iter().any(|it| it.id == *id),
            Name::Group(_) => self.opened_project_of(name, snapshot).is_some(),
            // Not read yet: a container's image asked for (`v`) waits for them.
            Name::Image(_) if snapshot.images.is_empty() => true,
            Name::Image(id) => snapshot.images.iter().any(|it| it.id == *id),
            Name::Volume(name) => snapshot.volumes.iter().any(|it| it.name == *name),
            Name::Network(id) => snapshot.networks.iter().any(|it| it.id == *id),
            Name::Build(reference) => self.extra.builds.iter().any(|it| it.r#ref == *reference),
            Name::Model(id) => {
                self.extra.models.iter().flat_map(|it| &it.models).any(|it| it.id == *id)
            }
            Name::Apple(id) => self.extra.apple.iter().any(|it| it.id == *id),
        }
    }

    /// To another section: its own filter in the field, and what it lists read.
    pub fn go(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.section = section;
        let filter = self.part().filter.clone();
        self.filter.update(cx, |it, cx| it.set_text(&filter, cx));
        if self.opened.as_ref().and_then(|it| self.section_of(it)) != Some(section) {
            self.close_detail(cx);
        }
        self.wants(cx);
        window.focus(&self.focus, cx);
        self.make(cx);
    }

    pub fn set_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.part().filter == text {
            return;
        }
        self.part_mut().filter = text.to_owned();
        if self.filter.read(cx).text() != text {
            self.filter.update(cx, |it, cx| it.set_text(text, cx));
        }
        self.make(cx);
    }

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.set_filter(&text, cx);
            }
            FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Escaped => {
                self.set_filter("", cx);
                window.focus(&self.focus, cx);
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.window.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    /// A group folded or opened.
    pub fn fold(&mut self, id: &str, is_open: bool, cx: &mut Context<Self>) {
        if is_open {
            self.folded.remove(id);
        } else {
            self.folded.insert(id.to_owned());
        }
        self.make(cx);
    }

    /// The detail of what the row is.
    pub fn open_detail(&mut self, name: Name, cx: &mut Context<Self>) {
        if matches!(name, Name::Group(_)) && project_of(&name).is_none() {
            return;
        }
        if self.opened.as_ref() == Some(&name) {
            return;
        }
        if !self.tab.is_of(&name) {
            self.tab = Tab::first_of(&name);
        }
        self.opened = Some(name);
        self.follow_logs(cx);
        self.follow_build(cx);
        if self.tab == Tab::Inspect {
            self.read_inspect(cx);
        }
        if self.tab == Tab::Files {
            self.read_files(cx);
        }
        cx.notify();
    }

    pub fn close_detail(&mut self, cx: &mut Context<Self>) -> bool {
        if self.opened.take().is_none() {
            return false;
        }
        self.logs.stop(cx);
        self.follow_build(cx);
        cx.notify();
        true
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.follow_logs(cx);
        if tab == Tab::Inspect {
            self.read_inspect(cx);
        }
        if tab == Tab::Files {
            self.read_files(cx);
        }
        cx.notify();
    }

    /// The container the detail is of, as the engine listed it last.
    pub fn opened_container(
        &self,
        cx: &gpui::App,
    ) -> Option<overterm_docker::models::ContainerSummary> {
        let Some(Name::Container(id)) = &self.opened else { return None };
        self.hub.read(cx).snapshot.containers.iter().find(|it| it.id == *id).cloned()
    }

    /// The compose project the detail is of: the engine's, or the checkout's
    /// before it runs.
    pub fn opened_project(&self, cx: &gpui::App) -> Option<ComposeProject> {
        let opened = self.opened.as_ref()?;
        self.opened_project_of(opened, &self.hub.read(cx).snapshot).cloned()
    }

    fn opened_project_of<'a>(
        &'a self,
        name: &Name,
        snapshot: &'a overterm_docker::model::Snapshot,
    ) -> Option<&'a ComposeProject> {
        match project_of(name)? {
            (project, false) => snapshot.projects.iter().find(|it| it.name == project),
            (project, true) => self.planned.as_ref().filter(|it| it.name == project),
        }
    }

    /// The log is followed while its tab shows on a page on screen, and only
    /// then: a container's, or a project's services' merged.
    pub fn follow_logs(&mut self, cx: &mut Context<Self>) {
        let project = (self.is_shown && self.tab == Tab::Logs)
            .then(|| self.opened_project(cx))
            .flatten()
            .filter(|it| !it.planned);
        if let Some(project) = project {
            let hub = self.hub.read(cx);
            let (engine, endpoint) = (hub.engine(), hub.snapshot.endpoint.clone());
            let downloads = hub.home().map(|it| it.join("Downloads"));
            let Some(engine) = engine else { return self.logs.stop(cx) };
            let of = crate::logs::ProjectOf {
                engine,
                endpoint: endpoint.as_ref(),
                project: &project,
                downloads,
            };
            return self.logs.follow_project(of, cx);
        }
        let wanted =
            (self.is_shown && self.tab == Tab::Logs).then(|| self.opened_container(cx)).flatten();
        let hub = self.hub.read(cx);
        let (engine, endpoint) = (hub.engine(), hub.snapshot.endpoint.clone());
        let downloads = hub.home().map(|it| it.join("Downloads"));
        match (wanted, engine) {
            (Some(container), Some(engine)) => {
                let endpoint = endpoint.as_ref();
                let of = crate::logs::Of { engine, endpoint, container: &container, downloads };
                self.logs.follow(of, cx);
            }
            _ => self.logs.stop(cx),
        }
    }

    /// What a key couldn't do, said until the next.
    pub fn refuse(&mut self, why: impl Into<String>, cx: &mut Context<Self>) {
        self.said = Some(why.into());
        cx.notify();
    }

    pub fn focus_filter(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.filter.focus_handle(cx), cx);
        self.filter.update(cx, |it, cx| it.select_all(cx));
    }
}
