//! The app in its windows: the terminals and files in their tabs, and what is
//! asked for of the whole app.

use std::any::Any;
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hasher as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_config::Action;
use ghostty_vt::{Key, Modifiers};
use gpui::{
    AnyView, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, EntityId,
    FocusHandle, Focusable as _, Pixels, SharedString, Subscription, Task, WeakEntity, Window,
    WindowHandle, WindowOptions,
};
use overterm_activity::agent::Agent;
use overterm_activity_page::{ACTIVITY, Activity, Link};
use overterm_agents::brief::Brief;
use overterm_agents::start::Conversation;
use overterm_agents_view::{AGENTS, Agents, SESSION, SESSIONS, Shows};
use overterm_api_page::{API, ApiPanel};
use overterm_browser_column::{BROWSER, BROWSER_PAGE, BrowserPanel, Store};
use overterm_changes::{CHANGES, Changes};
use overterm_checkpoints_view::{CHECKPOINTS, Checkpoints};
use overterm_command_line::typed::Shell;
use overterm_database_page::{DATABASE, DatabasePanel};
use overterm_disk_page::{DISK, Disk};
use overterm_docker_page::{DOCKER, RAIL as DOCKER_RAIL, SLOT as DOCKER_SLOT};
use overterm_editor::{EditorEvent, Target};
use overterm_field::here;
use overterm_files::{FILES, Files};
use overterm_inbox::{INBOX, Inbox};
use overterm_info::{Seen, Shown, TabInfo};
use overterm_kubernetes::{
    Does, KUBERNETES, KUBERNETES_CHART, KUBERNETES_RAIL, KUBERNETES_TEXT, Kubernetes,
    KubernetesChart, KubernetesRail, KubernetesText, Typed,
};
use overterm_layout::{
    Aside, FilePlace, Opening, PaneId, SavedAgent, SavedPin, Session, Sidebar, TabId,
};
use overterm_notes_view::{GRAPH, GraphPanel, NOTES, NotesPanel, OpenFiles, Pull, Pulls, Written};
use overterm_overgit::{OVERGIT, Overgit};
use overterm_platform::Folder;
use overterm_pullrequests::{PULL_REQUEST, PullRequests};
use overterm_review::{REVIEW, Review};
use overterm_settings_page::SETTINGS;
use overterm_snippets_view::{SNIPPETS, Snippets};
use overterm_tasks_view::COMPARISON;
use overterm_terminal::{Named, TerminalPane, TerminalSettings};
use overterm_terraform_view::{EVERY, EveryRoot, PLAN, Plans, ROOTS, ReviewedRoots, Roots};
use overterm_usage_view::{Page as UsagePage, USAGE};
use overterm_window::{
    About, Corner, Entry, Front, Host, Item, Left, MenuItem, Moment, Panel, Recalled, Row, Says,
    TAB_LIST, TabList, Takes, TellCheckout, Where, Wishes, Word, WordIs, Workspace,
};

use crate::NAME;
use crate::config::Configuration;
use crate::document::Document;
use crate::editing::Editing;
use crate::notices::Told;
use crate::panes::Panes;
use crate::session::Keeper;
use crate::settings::{Changed, Marks, Settings};
use crate::terraform::Pressed;

/// How long a new shell is waited for: a home whose files take longer is slow every day.
pub(crate) const PATIENCE: Duration = Duration::from_secs(20);
pub(crate) const MOMENT: Duration = Duration::from_millis(50);

/// What a window has beside its tabs, before there is a window: their keys.
pub static PANELS: [&About; 34] = [
    &SETTINGS,
    &FILES,
    &OVERGIT,
    &TAB_LIST,
    &NOTES,
    &GRAPH,
    &SESSIONS,
    &SNIPPETS,
    &INBOX,
    &CHANGES,
    &overterm_search_view::RESULTS,
    &PULL_REQUEST,
    &CHECKPOINTS,
    &REVIEW,
    &AGENTS,
    &COMPARISON,
    &ACTIVITY,
    &DISK,
    &KUBERNETES,
    &KUBERNETES_RAIL,
    &KUBERNETES_CHART,
    &KUBERNETES_TEXT,
    &DOCKER,
    &DOCKER_RAIL,
    &DOCKER_SLOT,
    &DATABASE,
    &API,
    &ROOTS,
    &EVERY,
    &PLAN,
    &BROWSER,
    &BROWSER_PAGE,
    &SESSION,
    &USAGE,
];

impl Editing {
    /// A terminal, with one more variable from the start.
    pub(crate) fn terminal_with(
        &self,
        variable: Option<(String, String)>,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let settings = self.configuration.read(cx).settings().clone();
        let tag = self.panes.update(cx, |it, _| it.name());
        // First: whatever else has one of its names is what counts.
        let mut variables = self.began.reserved.environment(directory.as_deref());
        if let Some(tag) = &tag {
            variables.extend(self.panes.read(cx).variables(tag));
        }
        if let Some(tag) = &tag {
            variables.extend(self.agents.update(cx, |it, _| it.enter(tag)));
        }
        let began = directory.clone();
        variables.extend(crate::helpers::path(&self.launch.platform));
        variables.extend(variable);
        let launch = overterm_terminal::Launch { directory, variables, ..self.launch.clone() };
        let pane = match TerminalPane::open(launch, settings, window, cx) {
            Ok(pane) => pane,
            Err(error) => {
                if let Some(tag) = &tag {
                    self.agents.update(cx, |it, _| it.leave(tag));
                }
                return Err(format!("The terminal could not be opened: {error}."));
            }
        };
        let writes = self.terraforms.read(cx).writes().clone();
        let folder = began.clone().or_else(|| self.home());
        writes.update(cx, |it, cx| it.follows(&pane, began, cx));
        crate::lines::follow(&self.clusters, &pane, folder.unwrap_or_default(), cx);
        overterm_blocks_view::follow(&pane, cx);
        if let Some(tag) = tag {
            self.agents.update(cx, |it, cx| it.runs(&pane, tag.clone(), cx));
            self.panes.update(cx, |it, cx| it.enter(&pane, tag.clone(), cx));
            let news = self.told.clone();
            let told = move |tab, cx: &mut App| news.update(cx, |it, cx| it.more(tab, cx));
            self.disk.minds_failures(&pane, tag.clone(), told, cx);
            let settings = self.settings.clone();
            self.reads.follows(&pane, tag, move |cx| settings.read(cx).minds(), cx);
        }
        Ok(pane)
    }
}

impl Host for Editing {
    fn terminal(
        &self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        self.terminal_with(None, directory, window, cx)
    }

    fn pinned_terminal(
        &self,
        directory: Option<PathBuf>,
        pin: SavedPin,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        crate::pinned::opens(self, directory, pin, window, cx)
    }

    fn pin_of(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<SavedPin> {
        self.clusters.read(cx).pin_of(terminal.entity_id())
    }

    fn is_started_by_agent(&self, terminal: &Entity<TerminalPane>, cx: &App) -> bool {
        self.agents.read(cx).is_proposed(terminal)
    }

    fn set_started_by_agent(&self, terminal: &Entity<TerminalPane>, cx: &mut App) {
        self.agents.update(cx, |it, cx| it.marks_proposed(terminal, cx));
    }

    fn new_agent(
        &self,
        agent: Agent,
        is_isolated: bool,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        // In the worktree of a task that was begun isolated, one more is held as its first is.
        // One that has no sandbox at all stays what the person asked for.
        // In a container's, all are in it, and one that can't be is asked about.
        let is_offered = overterm_agents::isolation::offered(agent).is_ok();
        let own = directory.as_ref().and_then(|it| crate::earlier::way(&self.began, it));
        let own = own.filter(|it| is_offered || it != crate::agents::SANDBOX);
        let how = own.or_else(|| crate::agents::way_of(is_isolated, None));
        let pane = self.terminal(directory, window, cx)?;
        self.agents.update(cx, |it, cx| it.start(&pane, agent, Conversation::New, how, cx));
        crate::learning::note(overterm_onboarding::start_state::Event::AgentTabStarted, cx);
        Ok(pane)
    }

    fn palette(&self, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        use overterm_palette_view::rows::{self, Set};
        if overterm_palette_view::is_open(workspace) {
            return overterm_palette_view::toggle(
                workspace,
                vec![],
                vec![],
                None,
                None,
                window,
                cx,
            );
        }
        // T3 counts this showing first, so its hint row says it now.
        crate::learning::note(overterm_onboarding::start_state::Event::PaletteOpened, cx);
        let tip = crate::learning::palette_tip(cx);
        let own = self.settings.clone();
        let set: Set =
            Rc::new(move |key, value, cx| own.update(cx, |it, cx| it.set(key, value, cx)));
        let settings = self.settings.read(cx);
        let open: rows::Open = Rc::new(overterm_settings_page::open_at);
        let mut extra = rows::setting_entries(&|key| settings.value(key), &set, &open);
        let now = settings.value(rows::THEME).and_then(|it| it.as_str().map(str::to_owned));
        let user = crate::config::places(&self.launch.platform).themes;
        let themes = rows::theme_entries(user, now, set, cx);
        let front = workspace.front_item().cloned();
        let document = front.as_ref().and_then(document_of);
        extra.extend(document.as_ref().and_then(|it| crate::noted::run_row(it, cx)));
        extra.extend(crate::sessions::row(self, workspace, cx));
        extra.extend(crate::layouts::rows(self, workspace));
        extra.extend(crate::working_sets::rows(self, workspace));
        let templates = document.and_then(|it| crate::noted::template_rows(&it, cx));
        let reading = std::iter::once(themes).chain(templates).collect();
        let front = front.map(|it| it.file(cx));
        let notes = crate::noted::palette_rows(&self.notes, front);
        overterm_palette_view::toggle(workspace, extra, reading, Some(notes), tip, window, cx);
    }

    fn search(&self, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        // From the editor, what is selected there is the query.
        let open = workspace.front_item().and_then(|it| it.as_any().downcast_ref::<OpenFile>());
        let editor = open.and_then(|it| it.document.read(cx).editor().cloned());
        let needle = editor.and_then(|editor| {
            let editor = editor.read(cx);
            let first = editor.selections(cx).into_iter().find(|it| !it.is_empty())?;
            let text = editor.text().slice(first).to_string();
            overterm_search::spotlight::needle(&text).map(str::to_owned)
        });
        let inside = self.notes.read(cx).inside();
        let asked = overterm_search_view::Asked {
            needle,
            notes: inside.map(crate::noted::looked_in),
            ..<_>::default()
        };
        looks(&self.launch, asked, workspace, window, cx);
    }

    fn clipboard(
        &self,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        overterm_clipboard_view::toggle(workspace, window, cx);
    }

    fn pane_commands(
        &self,
        asked: overterm_window::commands::Blocks,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        overterm_blocks_view::act(asked, workspace, window, cx);
    }

    fn new_task(&self, workspace: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        crate::tasks::ask(self, workspace, None, window, cx);
    }

    fn ask_agent(
        &self,
        brief: overterm_agents::brief::Brief,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        crate::asking::ask(self, brief, workspace, window, cx);
    }

    fn is_missing(&self, agent: Agent, cx: &mut App) -> Option<Task<bool>> {
        self.agents.update(cx, |it, cx| it.is_missing(agent, cx))
    }

    fn file(&self, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) -> Rc<dyn Item> {
        let document = cx.new(|cx| Document::open(file.to_owned(), self, window, cx));
        let listening = RefCell::new(Some(listen(&document, window, cx)));
        Rc::new(OpenFile { document, listening })
    }

    fn home(&self) -> Option<PathBuf> {
        Some(self.launch.platform.folders().path(Folder::Home).to_owned())
    }

    fn opener(&self, _: &App) -> Option<SharedString> {
        self.kept.opener().map(|it| it.1.into())
    }

    fn open_named(&self, named: &Named, window: &mut Window, cx: &mut Context<Workspace>) {
        crate::named::open(self, named, window, cx);
    }

    fn open_elsewhere(
        &self,
        file: &Path,
        asks: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        crate::openers::open(self, file, asks, window, cx);
    }

    fn offer_runnables(&self, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) {
        crate::runnables::offer(self, file, window, cx);
    }

    fn wishes(&self, cx: &App) -> Wishes {
        self.settings.read(cx).wishes()
    }

    fn tell_checkout(&self, directory: PathBuf, tell: TellCheckout, cx: &App) -> Task<()> {
        match self.checkouts.clone() {
            Some(it) => cx.background_executor().spawn(it.tell(directory, tell)),
            None => Task::ready(()),
        }
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let files = Files::new(self.launch.platform.clone(), cx);
        let reads = self.reads.clone();
        let settings = self.settings.clone();
        let wishes = move |cx: &App| settings.read(cx).activity();
        let activity = Activity::new(reads, wishes, window, cx);
        let left_behind = |tab: overterm_layout::TabId, window: &mut Window, cx: &mut App| {
            let tab = overterm_activity::context::TabId(tab.number());
            overterm_activity_page::show(Link::LeftBehind(tab), window, cx);
        };
        let settings = self.settings.clone();
        let wishes = move |cx: &App| settings.read(cx).disk();
        let disk =
            Disk::new(self.disk.clone(), crate::tasks::Shown(self.clone()), wishes, window, cx);
        let changes = Changes::new(&self.launch.platform, &self.launch.processes, window, cx);
        changes.mark(&files, cx);
        let review = Review::new(&self.launch.platform, &self.launch.processes, window, cx);
        let pull_requests =
            PullRequests::new(&self.launch.platform, &self.launch.processes, window, cx);
        let reviews = review.clone();
        pull_requests.on_review(
            move |root, number, window, cx| {
                reviews.open(root, overterm_git::review::Source::PullRequest(number), window, cx);
            },
            cx,
        );
        let editing = self.clone();
        pull_requests.on_new_task(
            move |asked, window, cx| {
                let Some(workspace) = window.root::<Workspace>().flatten() else { return };
                let fill = overterm_tasks_view::Fill {
                    branch: asked.branch,
                    base: asked.base,
                    text: asked.text,
                };
                workspace.update(cx, |it, cx| {
                    crate::tasks::ask_filled(&editing, it, None, Some(fill), window, cx);
                });
            },
            cx,
        );
        let overgit = Overgit::new(&self.launch.platform, &self.launch.processes, window, cx)
            .with_lists(crate::pulls::lists(), cx);
        let pulls = pull_requests.clone();
        overgit.on_pull_request(
            move |number, window, cx| pulls.show_from(OVERGIT.id, number, window, cx),
            cx,
        );
        crate::pulls::keep(cx.entity_id(), overgit.clone(), pull_requests.clone(), cx);
        let reviews = review.clone();
        overgit.on_review(
            move |root, sha, window, cx| {
                let source = overterm_git::review::Source::Commits { from: sha.clone(), to: sha };
                reviews.open(root, source, window, cx);
            },
            cx,
        );
        let records = Rc::new(crate::records::Shown(self.records.clone()));
        let checkpoints = Checkpoints::new(records, cx);
        let shown = Rc::new(crate::tasks::Shown(self.clone()));
        let (board, comparison) = overterm_tasks_view::panels(shown, cx);
        let reads = overterm_agents_view::Reads {
            readings: self.panes.read(cx).readings().clone(),
            logs: self.logs.clone(),
            source: Rc::new(Glance(self.clone())),
        };
        let agents = Agents::new(reads, board, cx);
        let usage = UsagePage::new(
            self.usage.clone(),
            self.launch.platform.folders().path(Folder::Home),
            cx,
        );
        let earlier = Rc::new(crate::earlier::Earlier::new(self.clone()));
        let (sessions, session) = overterm_agents_view::earlier(earlier, window, cx);
        let settings = self.settings.clone();
        let wishes = move |cx: &App| settings.read(cx).browser();
        // An isolated run keeps its pages' data in memory: never the person's.
        let store = if self.launch.platform.is_isolated() { Store::Memory } else { Store::Kept };
        let readings = self.panes.read(cx).readings().clone();
        let folders = self.launch.platform.folders();
        let browser_files = overterm_browser_column::Files {
            history: folders.path(Folder::Support).join(overterm_browser::history_store::FILE),
            permissions: folders.path(Folder::Support).join("browser-site-permissions.json"),
            content_rules: folders.path(Folder::Support).join("WebKit").join("ContentRuleLists"),
            downloads: folders.path(Folder::Downloads).to_owned(),
            openers: self.launch.platform.openers().clone(),
        };
        let browser = BrowserPanel::new(wishes, store, window, cx)
            .with_servers(crate::browsing::servers(readings), cx)
            .with_files(browser_files, cx);
        let settings = self.settings.clone();
        let browser =
            browser.with_profiles(Rc::new(move |cx| settings.read(cx).browser_profiles()), cx);
        let settings = self.settings.clone();
        let writes: overterm_browser_column::Writes = Rc::new(move |key, value, cx| {
            let value = overterm_settings::value::Value::from_json(&value);
            settings.update(cx, |it, cx| it.set(key, value, cx));
        });
        let browser = browser.with_writes(writes, cx);
        // A page's notification goes through the app's notifier; an isolated
        // run records it instead, and never shares the location.
        let platform = &self.launch.platform;
        let news = self.told.clone();
        let notices: overterm_browser_column::Notices = Rc::new(move |page, in_sight, cx| {
            news.update(cx, |it, cx| it.tell_page(page, in_sight, cx));
        });
        let system = overterm_browser_column::System {
            notices: (!platform.is_isolated()).then_some(notices),
            shares_location: platform.shares_location(),
        };
        let browser = browser.with_system(system, cx);
        let browser = Rc::new(browser);
        let opens = browser.clone();
        let home = self.launch.platform.folders().path(Folder::Home).to_owned();
        let clusters = self.clusters.clone();
        let asks_why = move |tab: TabId, window: &mut Window, cx: &mut App| {
            overterm_kubernetes::ask_why(&clusters, tab, window, cx);
        };
        let clusters = self.clusters.clone();
        let types: overterm_kubernetes::Types =
            Rc::new(move |workspace, typed, window, cx| match typed {
                Typed::Line(line) => type_in(workspace, home.clone(), line, false, window, cx),
                Typed::Program { program, words } => {
                    let line = move |shell: &str| Shell::named(shell)?.line(&[], program, &words);
                    let not = format!("The line of {program} wasn’t typed");
                    told_in(workspace, home.clone(), (not, line, false), window, cx);
                }
                Typed::Database(found) => overterm_database_page::open_found(*found, window, cx),
                Typed::Variable { checkout, name, value } => {
                    overterm_api_page::add_variable(checkout, name, value, window, cx);
                }
                Typed::Trace { connection, trace } => {
                    overterm_database_page::open_trace(connection, trace, window, cx);
                }
                Typed::Image { name, digest } => {
                    overterm_docker_page::show_image(name, digest, window, cx);
                }
                Typed::Address(address) => {
                    // Elsewhere it goes to the system's own browser.
                    if overterm_browser_column::can_lay_pages() {
                        workspace.show_aside(BROWSER.id, window, cx);
                    }
                    // The column asks the window which tab is in front.
                    let opens = opens.clone();
                    window.defer(cx, move |window, cx| opens.open(&address, window, cx));
                }
                Typed::Kubeconfig { value, folder, pin, does } => {
                    let folder = folder.unwrap_or_else(|| home.clone());
                    let set = ("KUBECONFIG", value);
                    if let Some(terminal) = set_in(workspace, folder, set, does, window, cx) {
                        clusters.update(cx, |it, cx| it.pins(&terminal, *pin, cx));
                    }
                }
            });
        let kubernetes = Kubernetes::new(self.clusters.clone(), types, window, cx);
        let kubernetes_rail = KubernetesRail::new(&kubernetes, &self.launch.processes, cx);
        let kubernetes_chart = KubernetesChart::new(&kubernetes, cx);
        let kubernetes_text = KubernetesText::new(&kubernetes, window, cx);
        let reviews = review.clone();
        kubernetes_rail
            .on_review(move |root, source, window, cx| reviews.open(root, source, window, cx), cx);
        let home = self.launch.platform.folders().path(Folder::Home).to_owned();
        let types: overterm_docker_page::Types = Rc::new(move |workspace, typed, window, cx| {
            let folder = typed.folder.unwrap_or_else(|| home.clone());
            type_in(workspace, folder, typed.line, false, window, cx);
        });
        let home = self.launch.platform.folders().path(Folder::Home).to_owned();
        let shells: overterm_docker_page::Shells = Rc::new(move |workspace, typed, window, cx| {
            let folder = typed.folder.unwrap_or_else(|| home.clone());
            let terminal = workspace.loose_terminal(Some(folder), window, cx)?;
            let (weak, line) = (terminal.downgrade(), typed.line);
            cx.spawn_in(window, async move |_, cx| {
                crate::host::types(&weak, &line, true, cx).await
            })
            .detach();
            Ok(terminal)
        });
        let database: overterm_docker_page::OpensDatabase =
            Rc::new(|_, found, window, cx| overterm_database_page::open_found(found, window, cx));
        let database = self.settings.read(cx).is_on("database.enabled").then_some(database);
        let (docker, docker_rail, docker_slot) =
            overterm_docker_page::panels(self.docker.clone(), types, shells, database, window, cx);
        let databases = DatabasePanel::new(self.databases.clone(), window, cx);
        let apis = ApiPanel::new(self.apis.clone(), window, cx);
        let open = OpenFiles {
            opens: Rc::new(open_at),
            changes: Rc::new(change_open),
            reads: Rc::new(written_in_front),
            prints: Rc::new(|workspace, to, window, cx| {
                if let Some(document) = workspace.front_item().and_then(document_of) {
                    document.update(cx, |it, cx| it.print(to, window, cx));
                }
            }),
            pictures: Rc::new(|workspace, to, window, cx| {
                if let Some(document) = workspace.front_item().and_then(document_of) {
                    document.update(cx, |it, cx| it.picture(to, window, cx));
                }
            }),
            turns_live: Rc::new(|workspace, window, cx| {
                if let Some(document) = workspace.front_item().and_then(document_of) {
                    document.update(cx, |it, cx| it.turn_live(window, cx));
                }
            }),
            searches: {
                let launch = self.launch.clone();
                Rc::new(move |workspace, inside, words, window, cx| {
                    crate::noted::look_in(inside, words, &launch, workspace, window, cx);
                })
            },
        };
        let notes = NotesPanel::new(self.notes.clone(), open, window, cx);
        let reviews = review.clone();
        notes.on_review(move |root, source, window, cx| reviews.open(root, source, window, cx), cx);
        let (pulls, sent) = (pull_requests.clone(), pull_requests.clone());
        let pulls = Pulls {
            shown: Rc::new(move |cx| {
                let (checkout, number) = pulls.shown(cx)?;
                Some(Pull { checkout, number })
            }),
            sent: Rc::new(move |cx| sent.read_again(cx)),
        };
        notes.on_pull_request(pulls, cx);
        let graph = GraphPanel::new(&notes, window, cx);
        let around = Rc::new(crate::terraform::Beside(self.settings.clone()));
        let plans = Plans::new(&self.terraform, around, cx);
        let types = Rc::new(
            |it: &mut Workspace,
             folder: PathBuf,
             line: String,
             window: &mut Window,
             cx: &mut Context<Workspace>| {
                type_in(it, folder, line, false, window, cx);
            },
        );
        notes.on_diagrams(crate::drawings::of(&docker_rail, &plans, &kubernetes, cx), cx);
        let roots = Roots::new(&self.terraform, &plans, &self.launch.platform, types, cx);
        let every = EveryRoot::new(&self.terraform, &roots, window, cx);
        let (platform, processes) = (&self.launch.platform, &self.launch.processes);
        let touched = ReviewedRoots::new(&self.terraform, &roots, platform, processes, cx);
        let review = review.with_section(Rc::new(crate::terraform::InReview(touched)), cx);
        let page = crate::settings::Page {
            settings: self.settings.clone(),
            themes: crate::config::places(&self.launch.platform).themes,
            updates: self.updates.clone(),
            trash: self.launch.platform.trash(),
            platform: self.launch.platform.clone(),
            agents: self.agents.clone(),
            parts: [(overterm_settings::schema::Section::Browser, browser.site_permissions(cx))]
                .into_iter()
                .chain(
                    overterm_clipboard_view::settings_part(cx)
                        .map(|it| (overterm_settings::schema::Section::Clipboard, it)),
                )
                .collect(),
        };
        let settings = overterm_settings_page::Settings::new(page, window, cx);
        let file = overterm_snippets::file(self.launch.platform.folders());
        let snippets = Snippets::new(file, window, cx);
        let (platform, processes) = (&self.launch.platform, &self.launch.processes);
        let simulator = crate::simulator::panel(platform, processes, &self.settings, window, cx);
        let mut panels: Vec<Rc<dyn Panel>> = vec![
            Rc::new(settings),
            Rc::new(files),
            Rc::new(overgit),
            Rc::new(TabList::new(cx)),
            Rc::new(notes),
            Rc::new(graph),
            Rc::new(sessions),
            Rc::new(snippets),
            Rc::new(Inbox::showing(left_behind, cx).asking(asks_why, cx).mending(
                |tab, _, cx| crate::pulls::show_log(tab, cx),
                |tab, _, cx| crate::pulls::fix(tab, cx),
                cx,
            )),
            Rc::new(changes),
            Rc::new(overterm_search_view::Results::new(
                overterm_search_view::Reader::new(
                    &self.launch.processes,
                    &self.launch.platform.environment(),
                ),
                cx,
            )),
            Rc::new(pull_requests),
            Rc::new(checkpoints),
            Rc::new(review),
            Rc::new(agents),
            Rc::new(comparison),
            Rc::new(activity),
            Rc::new(disk),
            Rc::new(kubernetes),
            Rc::new(kubernetes_rail),
            Rc::new(kubernetes_chart),
            Rc::new(kubernetes_text),
            Rc::new(docker),
            Rc::new(docker_rail),
            Rc::new(docker_slot),
            Rc::new(databases),
            Rc::new(apis),
            Rc::new(roots),
            Rc::new(every),
            Rc::new(plans),
            Rc::new(browser.page()),
            browser,
            Rc::new(session),
            Rc::new(usage),
        ];
        panels.extend(simulator);
        panels
    }

    fn link_to(&self, tab: TabId, name: &str) -> Option<String> {
        crate::links::come_here(&self.launch.platform).then(|| crate::links::to_tab(tab, name))
    }

    fn queue_prompt(
        &self,
        pane: PaneId,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let prompts = self.agents.read(cx).prompts().clone();
        crate::prompts::show(&prompts, pane, workspace, window, cx);
    }

    fn says_of(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Says {
        let agents = self.agents.read(cx);
        let mut says = agents.says_of(terminal);
        says.bar.extend(agents.prompts().read(cx).says_of(terminal));
        let pinned = self.clusters.read(cx).word_of(terminal.entity_id());
        if let Some(it) = pinned {
            // Before all others: where there is no room, those give way.
            says.card = says.card.or_else(|| Some(it.word.clone()));
            says.bar.insert(0, it);
        }
        let are_marks_read = self.settings.read(cx).marks() != Marks::NotRead;
        let warns = self.clusters.read(cx).warns_of(terminal.entity_id(), are_marks_read);
        if let Some(it) = warns {
            says.card = says.card.filter(|_| it.is != WordIs::Warns).or(Some(it.word.clone()));
            says.bar.insert(0, it);
        }
        says.bar.extend(self.disk.full_word(terminal.entity_id()));
        // The ports last, beside what the tab's mark says.
        says.bar.extend(self.clusters.read(cx).forward_words(terminal.entity_id()));
        says.bar.extend(self.reads.port_words(terminal, cx));
        says
    }

    fn word_pressed(&self, terminal: &Entity<TerminalPane>, word: &Word, cx: &mut App) {
        if self.disk.full_word(terminal.entity_id()).as_ref() == Some(word) {
            return self.disk.show_what_could_go(terminal, cx);
        }
        let agents = self.agents.clone();
        if agents.update(cx, |it, cx| it.allows_again(terminal, &word.word, cx)) {
            return;
        }
        let clusters = self.clusters.read(cx);
        if let Some(id) = clusters.forward_of_word(terminal.entity_id(), word) {
            let url = clusters.forward(id).map(|it| it.kept.goes.url());
            return url.into_iter().for_each(|it| cx.open_url(&it));
        }
        match word.is {
            WordIs::Pill(_) => self.reads.open_port(terminal, word, cx),
            WordIs::Opens => {
                let prompts = self.agents.read(cx).prompts().clone();
                crate::prompts::show_of(&prompts, terminal, cx);
            }
            _ => self.agents.update(cx, |it, cx| it.word_pressed(terminal, cx)),
        }
    }

    fn word_lines(&self, terminal: &Entity<TerminalPane>, word: &Word, cx: &App) -> Vec<Entry> {
        let forward = self.clusters.read(cx).forward_of_word(terminal.entity_id(), word);
        if let Some(id) = forward {
            return overterm_kubernetes::forward_menu(&self.clusters, id, cx);
        }
        let has_page = self.settings.read(cx).activity().is_on;
        self.reads.port_lines(terminal, word, has_page, cx)
    }

    fn agent_is_at(
        &self,
        moment: Moment,
        agent: Agent,
        folder: &Path,
        cx: &mut Context<Workspace>,
    ) {
        self.records.update(cx, |it, cx| it.at(moment, agent, folder, cx));
    }

    fn can_suspend(&self) -> bool {
        cfg!(unix)
    }

    fn suspend(&self, panes: Vec<Entity<TerminalPane>>, cx: &mut App) -> Task<Result<(), String>> {
        let programs = panes.iter().filter_map(|it| it.read(cx).root()).collect();
        let panes = panes.iter().map(Entity::entity_id).collect();
        self.panes.update(cx, |it, cx| it.suspend(panes, programs, cx))
    }

    fn resume(&self, panes: Vec<Entity<TerminalPane>>, cx: &mut App) {
        let panes: Vec<_> = panes.iter().map(Entity::entity_id).collect();
        self.panes.update(cx, |it, _| it.resume(&panes));
    }

    fn tab_info(&self, tab: TabId, cx: &mut Context<Workspace>) -> Option<AnyView> {
        let window = cx.weak_entity();
        let of_disk = window.clone();
        let panes = self.panes.clone();
        let home = self.home().map(|it| it.display().to_string().into());
        let settings = self.settings.clone();
        let clusters = self.clusters.clone();
        let reserved = self.began.reserved.clone();
        let seen = move |cx: &App| {
            let Some(window) = window.upgrade() else { return Seen::default() };
            let it = window.read(cx);
            let Some(about) = it.tabs().get(tab) else { return Seen::default() };
            let called = it.called(tab, cx).into_iter();
            let known = panes.read(cx);
            Seen {
                title: about.title().to_owned().into(),
                folder: about.directory.as_deref().map(|folder| it.tilde(folder).into()),
                branch: it.branch(about).map(|it| it.to_owned().into()),
                ports: about
                    .directory
                    .as_deref()
                    .and_then(|it| Some(reserved.around(it)?.said().into())),
                panes: called
                    .filter_map(|(it, name)| Some((known.tag(&it)?, name.into())))
                    .collect(),
                forwards: it
                    .called(tab, cx)
                    .iter()
                    .flat_map(|(it, _)| clusters.read(cx).forward_lines(it.entity_id()))
                    .collect(),
                has_disk: it.checkout(about).is_some() && settings.read(cx).disk().is_on,
                home: home.clone(),
                theme: Some(*it.theme()),
                budget: crate::usage::budget(settings.read(cx)),
            }
        };
        // This window is at work now: its tabs are told of right after.
        let panes = self.panes.clone();
        cx.defer(move |cx| panes.update(cx, Panes::tell));
        let id = overterm_activity::context::TabId(tab.number());
        let readings = self.panes.read(cx).readings().clone();
        let logs = self.logs.clone();
        let shows = move |shown: Shown, window: &mut Window, cx: &mut App| {
            let link = match shown {
                Shown::Free(port, protocol) => {
                    return overterm_activity_page::free(port, protocol, id, window, cx);
                }
                Shown::Disk => {
                    let top = of_disk.upgrade().and_then(|it| {
                        let it = it.read(cx);
                        Some(it.checkout(it.tabs().get(tab)?)?.top.clone())
                    });
                    if let Some(top) = top {
                        overterm_disk_page::show(
                            overterm_disk_page::Link::Checkout(top),
                            window,
                            cx,
                        );
                    }
                    return;
                }
                Shown::Tab => Link::Tab(id),
                Shown::Process(process) => Link::Process(process, Some(id)),
                Shown::Port(port, protocol) => Link::Port { port, protocol, tab: Some(id) },
            };
            overterm_activity_page::show(link, window, cx);
        };
        let info = cx.new(|cx| TabInfo::new(id, &readings, logs, seen, cx).showing(shows));
        Some(info.into())
    }

    fn tab_lines(
        &self,
        tab: TabId,
        terminals: &[&Entity<TerminalPane>],
        cx: &App,
    ) -> Vec<MenuItem> {
        let link = Link::Tab(overterm_activity::context::TabId(tab.number()));
        let mut lines = vec![MenuItem::new("Show in Activity", move |window, cx| {
            overterm_activity_page::show(link, window, cx);
        })];
        if let Some(name) = self.clusters.read(cx).marks_for(tab) {
            let clusters = self.clusters.clone();
            lines.push(MenuItem::new(format!("Ask Why {name} Fails…"), move |window, cx| {
                overterm_kubernetes::ask_why(&clusters, tab, window, cx);
            }));
        }
        let agents = self.agents.read(cx);
        let has_agent = terminals.iter().any(|it| agents.saved(it).is_some());
        if has_agent && self.notes.read(cx).is_on() {
            let editing = self.clone();
            lines.push(MenuItem::new(crate::sessions::NAME, move |_, cx| {
                crate::sessions::save(&editing, tab, cx);
            }));
        }
        lines
    }

    fn menus(&self) -> Vec<gpui::Menu> {
        // A Mac has a bar for them.
        if cfg!(target_os = "macos") { Vec::new() } else { crate::menu_bar::menus() }
    }

    fn commands(&self) -> Vec<gpui::Menu> {
        crate::menu_bar::menus()
    }

    fn leaves_to_menus(&self, action: &dyn gpui::Action) -> bool {
        crate::menu_bar::is_left_to_it(action)
    }

    fn rows(&self, front: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        crate::tasks::preset_rows(self, front, cx)
    }

    fn sidebar(&self, _: &App) -> Sidebar {
        self.kept.sidebar()
    }

    fn keep_sidebar(&self, sidebar: &Sidebar, cx: &mut App) {
        if self.kept.keep_sidebar(sidebar) {
            self.write_kept(cx);
        }
    }

    fn aside(&self, _: &App) -> Aside {
        self.kept.aside()
    }

    fn keep_aside(&self, aside: &Aside, cx: &mut App) {
        if self.kept.keep_aside(aside) {
            self.write_kept(cx);
        }
    }

    fn open_with(&self, takes: Takes, beside: &Workspace, cx: &mut App) {
        let place = beside.place().cloned().map(Where::Beside).unwrap_or_default();
        open_window(self.clone(), First::Taken(takes), &place, cx).detach();
    }

    fn window_goes(&self, window: &Workspace, cx: &mut Context<Workspace>) {
        let id = cx.entity_id();
        self.session.update(cx, |session, cx| session.goes(id, window, cx));
    }

    fn perform(&self, action: &Action, asked: &Workspace, cx: &mut App) {
        match action {
            Action::NewWindow => {
                let first = First::Terminal(asked.directory().map(Path::to_owned));
                let place = asked.place().cloned().map(Where::Beside).unwrap_or_default();
                open_window(self.clone(), first, &place, cx).detach();
            }
            Action::Quit => cx.defer(overterm_window::quit),
            Action::ReloadConfig => self.configuration.update(cx, Configuration::reload),
            _ => {}
        }
    }
}

/// What the agents' cards ask of the app.
struct Glance(Editing);

impl overterm_agents_view::Source for Glance {
    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>> {
        self.0.panes.read(cx).tag(terminal)
    }

    fn status(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<SharedString> {
        self.0.agents.read(cx).says_of(terminal).card
    }

    fn left_behind(&self, tab: TabId, cx: &App) -> usize {
        self.0.reads.left_in(overterm_activity::context::TabId(tab.number()), cx)
    }

    fn has_activity(&self, cx: &App) -> bool {
        self.0.settings.read(cx).activity().is_on
    }

    fn has_notes(&self, cx: &App) -> bool {
        self.0.notes.read(cx).is_on()
    }

    fn shows(&self, what: Shows, window: &mut Window, cx: &mut App) {
        let id = |tab: TabId| overterm_activity::context::TabId(tab.number());
        let link = match what {
            Shows::Session(tab) => return crate::sessions::save(&self.0, tab, cx),
            Shows::Activity(tab) => Link::Tab(id(tab)),
            Shows::LeftBehind(tab) => Link::LeftBehind(id(tab)),
        };
        overterm_activity_page::show(link, window, cx);
    }
}

/// What the workspace a file is in does about what happens in it.
fn listen(
    document: &Entity<Document>,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Subscription {
    here::subscribe(document, window, cx, move |workspace, document, event, window, cx| match event
    {
        EditorEvent::Unsaved(_) => workspace.item_changed(window, cx),
        EditorEvent::SavedAs(file) => {
            document.update(cx, |document, cx| document.is_elsewhere(file, window, cx));
            workspace.item_changed(window, cx);
        }
        EditorEvent::SaveAll => cx.defer(overterm_window::save_all),
        // Vim's. What is unsaved is asked about, `!` or not: closing always
        // asks.
        EditorEvent::Close { .. } => {
            let is_it = |it: &Rc<dyn Item>| document_of(it).as_ref() == Some(document);
            let pane = workspace.items().find(|(_, it)| is_it(it)).map(|it| it.0);
            let tab = pane.and_then(|it| workspace.tabs().of_pane(it)).map(|it| it.id);
            workspace.close_tabs(tab.into_iter().collect(), window, cx);
        }
        EditorEvent::CloseAll { .. } => cx.defer(overterm_window::quit),
        EditorEvent::GoTo(target) => {
            let (target, here) = (target.clone(), window.window_handle().downcast());
            cx.defer(move |cx| go_to(&target, here, cx));
        }
        EditorEvent::OpenElsewhere { asks } => {
            let file = document.read(cx).file().to_owned();
            workspace.open_elsewhere(&file, *asks, window, cx);
        }
        EditorEvent::OfferRunnables => {
            let file = document.read(cx).file().to_owned();
            workspace.offer_runnables(&file, window, cx);
        }
        EditorEvent::CopyNoteLink => {
            if let Some(link) = document.read(cx).code_link(cx) {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
            }
        }
        EditorEvent::NotesMentioning => {
            let (inside, path, launch) = document.read(cx).named_in_notes(cx);
            match inside {
                Some(inside) => {
                    crate::noted::look_in(inside, path, &launch, workspace, window, cx);
                }
                // It says how to choose a vault.
                None => workspace.show_panel(overterm_notes_view::NOTES.id, window, cx),
            }
        }
        EditorEvent::Follow(to) => document.update(cx, |it, cx| it.follow(to, window, cx)),
        EditorEvent::Link(address) => cx.open_url(address),
        EditorEvent::FixProblems(fix) => {
            let brief = Brief {
                subject: fix.subject.clone(),
                text: fix.text.clone(),
                question: fix.question.clone(),
                is_made: true,
                folder: document.read(cx).file().parent().map(Path::to_owned),
                ..Brief::default()
            };
            workspace.ask_agent(brief, window, cx);
        }
        EditorEvent::HelperPressed => match document.read(cx).press(cx) {
            Some(Pressed::Goes(target)) => {
                let here = window.window_handle().downcast();
                cx.defer(move |cx| go_to(&target, here, cx));
            }
            Some(Pressed::Type(folder, line)) => {
                type_in(workspace, folder, line, false, window, cx)
            }
            Some(Pressed::Validates) => {
                if let Some(editor) = document.read(cx).editor().cloned() {
                    editor.update(cx, |editor, cx| editor.validate(window, cx));
                }
            }
            None => {}
        },
        // A tab shows nothing of these. Each is named, so that the next
        // one isn't left out unseen.
        EditorEvent::Opened
        | EditorEvent::NotOpened
        | EditorEvent::Changed
        | EditorEvent::Selected
        | EditorEvent::Saved
        | EditorEvent::Conflicts(_)
        | EditorEvent::Resolved
        | EditorEvent::Validate
        | EditorEvent::AllowServer
        | EditorEvent::Entered { .. } => {}
    })
}

/// A line in a new terminal, for the person to run; or run there at once, where they said
/// yes to it already. Only its shell gets it, once that waits
/// for one: a file that the shell reads first may ask something, and would take the line for
/// the answer. Where it isn't typed, a corner says so.
pub fn type_in(
    workspace: &mut Workspace,
    folder: PathBuf,
    line: impl AsRef<str> + 'static,
    is_run: bool,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let after = workspace.tabs().selected_id();
    workspace.open_terminal(Some(folder), Opening::Here, after, window, cx);
    let Some(terminal) = workspace.front_terminal().map(Entity::downgrade) else { return };
    cx.spawn_in(window, async move |this, cx| {
        let Some(Err(why)) = types(&terminal, line.as_ref(), is_run, cx).await else { return };
        here::update(&this, cx, |workspace, window, cx| {
            let words = format!("“{}” wasn’t typed: {why}", line.as_ref());
            let corner = Corner { title: "Terminal".into(), words: words.into(), open: None };
            workspace.show_corner(corner, |_, _, _| (), window, cx);
        });
    })
    .detach();
}

/// A new terminal with a variable set in it, in the words of its own shell and once that has
/// read the person's files, which may set the same one. `then` runs there at once.
fn set_in(
    workspace: &mut Workspace,
    folder: PathBuf,
    (name, value): (&'static str, String),
    then: Option<Does>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Entity<TerminalPane>> {
    let line = move |shell: &str| set_and_run(shell, name, &value, then.as_ref());
    let not = format!("{name} wasn’t set in the new terminal");
    told_in(workspace, folder, (not, line, true), window, cx)
}

/// A new terminal, told a line in the words of its own shell once that waits for one: what is
/// said where it can't be, the line, and whether it runs there at once.
pub(crate) fn told_in(
    workspace: &mut Workspace,
    folder: PathBuf,
    (not, line, is_run): (String, impl Fn(&str) -> Option<String> + 'static, bool),
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Entity<TerminalPane>> {
    let after = workspace.tabs().selected_id();
    workspace.open_terminal(Some(folder), Opening::Here, after, window, cx);
    let opened = workspace.front_terminal()?.clone();
    let terminal = opened.downgrade();
    cx.spawn_in(window, async move |this, cx| {
        let begun = Instant::now();
        let shell = loop {
            let shell =
                terminal.read_with(cx, |it, _| it.root().and(it.program()).map(str::to_owned));
            match shell {
                Err(_) => return,
                Ok(Some(shell)) => break Some(shell),
                Ok(None) if begun.elapsed() > PATIENCE => break None,
                Ok(None) => cx.background_executor().timer(MOMENT).await,
            }
        };
        let line = match &shell {
            Some(shell) => {
                line(shell).ok_or_else(|| format!("Overterm doesn’t know how {shell} is told"))
            }
            None => Err("no shell started in it".to_owned()),
        };
        let set = match line {
            Ok(line) => types(&terminal, &line, is_run, cx).await,
            Err(why) => Some(Err(why)),
        };
        let Some(Err(why)) = set else { return };
        here::update(&this, cx, |workspace, window, cx| {
            let words = format!("{not}: {why}");
            let corner = Corner { title: "Terminal".into(), words: words.into(), open: None };
            workspace.show_corner(corner, |_, _, _| (), window, cx);
        });
    })
    .detach();
    Some(opened)
}

/// One line for both: what comes after the program ends has the variable too.
fn set_and_run(shell: &str, name: &str, value: &str, then: Option<&Does>) -> Option<String> {
    let set = variable(shell, name, value)?;
    let shell = Shell::named(shell)?;
    let line = match then {
        None => return Some(set),
        Some(Does::Kubectl(words)) => shell.line(&[], "kubectl", words)?,
        Some(Does::Program(command)) => command.line(shell)?,
        Some(Does::Line(filled)) => filled.line(|it| shell.word(it))?,
    };
    Some(format!("{set}; {line}"))
}

/// The line that sets a variable for all that `shell` starts after it. None: nobody here
/// knows how, or it has no way to write the value.
pub(crate) fn variable(shell: &str, name: &str, value: &str) -> Option<String> {
    let words = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let shell = Shell::named(shell)?;
    match shell {
        Shell::Posix => shell.line(&[], "export", &words(&[&format!("{name}={value}")])),
        Shell::Fish => shell.line(&[], "set", &words(&["-gx", name, value])),
        Shell::PowerShell { .. } => {
            Some(shell.line(&[(name, value)], "", &[])?.trim_end_matches([' ', ';']).to_owned())
        }
    }
}

/// Types it, and Return where it `runs`, or says why not. What is told is whether the shell
/// marks its prompts, as it was before Return: a fast one has left it by the time that
/// anybody asks after. None: the terminal is gone.
pub async fn types(
    terminal: &WeakEntity<TerminalPane>,
    line: &str,
    runs: bool,
    cx: &mut AsyncApp,
) -> Option<Result<bool, String>> {
    let typed = terminal.read_with(cx, |it, _| it.typed_into()).ok()?;
    let begun = Instant::now();
    loop {
        let waits = terminal.read_with(cx, |it, _| {
            let (says_so, prints) = (it.says_when_it_waits(), it.prints() > 0);
            let (waits, runs_one) = (it.waits_for_a_line(), it.runs_something());
            // Of one that never says so this is all there is to go by.
            move || waits() || (!says_so && prints && !runs_one())
        });
        // It looks at the system's processes.
        let waits =
            cx.background_executor().spawn(async move { waits.ok().map(|it| it()) }).await?;
        let is_typed = terminal.update(cx, |it, cx| {
            let (is_untouched, marks) = (it.typed_into() == typed, it.marks_prompts());
            if waits && is_untouched {
                it.paste_text(line, cx);
                if runs {
                    it.press(Key::Enter, Modifiers::NONE, cx);
                }
            }
            is_untouched.then_some(waits.then_some(marks))
        });
        match is_typed.ok()? {
            Some(Some(marks)) => return Some(Ok(marks)),
            None => return Some(Err("something else was typed there first".into())),
            Some(None) if begun.elapsed() > PATIENCE => {
                let seconds = PATIENCE.as_secs();
                return Some(Err(format!(
                    "the shell didn’t wait for a line within {seconds} seconds"
                )));
            }
            Some(None) => cx.background_executor().timer(MOMENT).await,
        }
    }
}

/// A file in a tab.
struct OpenFile {
    document: Entity<Document>,
    /// The workspace's it is in: of one at a time.
    listening: RefCell<Option<Subscription>>,
}

impl Item for OpenFile {
    fn view(&self) -> AnyView {
        self.document.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.document.focus_handle(cx)
    }

    fn name(&self, cx: &App) -> SharedString {
        self.document.read(cx).name()
    }

    fn file(&self, cx: &App) -> PathBuf {
        self.document.read(cx).file().to_owned()
    }

    fn is_unsaved(&self, cx: &App) -> bool {
        self.document.read(cx).editor().is_some_and(|editor| editor.read(cx).is_unsaved())
    }

    fn unsaved(&self, cx: &App) -> Option<u64> {
        let editor = self.document.read(cx).editor()?.read(cx);
        editor.is_unsaved().then(|| {
            let mut hasher = DefaultHasher::new();
            editor.text().chunks().for_each(|it| hasher.write(it.as_bytes()));
            hasher.finish()
        })
    }

    fn may_close(&self, window: &mut Window, cx: &mut App) -> Task<bool> {
        match self.document.read(cx).editor().cloned() {
            Some(editor) => editor.update(cx, |editor, cx| editor.may_close(window, cx)),
            None => Task::ready(true),
        }
    }

    fn save(&self, window: &mut Window, cx: &mut App) {
        if let Some(editor) = self.document.read(cx).editor().cloned() {
            editor.update(cx, |editor, cx| editor.save(window, cx)).detach();
        }
    }

    fn apply(&self, settings: &TerminalSettings, _: &mut Window, cx: &mut App) {
        self.document.update(cx, |document, cx| document.set_settings(settings.clone(), cx));
    }

    fn typing_places(&self, cx: &App) -> Vec<Bounds<Pixels>> {
        self.document.read(cx).typing_places(cx)
    }

    fn place(&self, cx: &App) -> Option<FilePlace> {
        self.document.read(cx).place(cx)
    }

    fn go_back_to(&self, place: FilePlace, window: &mut Window, cx: &mut App) {
        self.document.update(cx, |document, cx| document.go_back_to(place, window, cx));
    }

    fn stays(&self, cx: &App) -> Option<&'static str> {
        self.document.read(cx).stays(cx)
    }

    fn leave_window(&self, window: &mut Window, cx: &mut App) {
        self.listening.take();
        self.document.update(cx, |document, cx| document.leave_window(window, cx));
    }

    fn enter_window(&self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.document.update(cx, |document, cx| document.enter_window(window, cx));
        self.listening.replace(Some(listen(&self.document, window, cx)));
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        self.document.read(cx).conflict_nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        let panes = self.document.read(cx).conflict_panes()?;
        crate::document::press_conflict(panes, id, window, cx)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Lays the window's search over it.
pub fn looks(
    launch: &overterm_terminal::Launch,
    asked: overterm_search_view::Asked,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let environment = launch.platform.environment();
    let reader = overterm_search_view::Reader::new(&launch.processes, &environment);
    let asked = overterm_search_view::Asked { reader, ..asked };
    overterm_search_view::toggle(workspace, asked, window, cx);
}

pub fn document_of(item: &Rc<dyn Item>) -> Option<Entity<Document>> {
    item.as_any().downcast_ref::<OpenFile>().map(|it| it.document.clone())
}

/// What a window opens with.
pub enum First {
    Terminal(Option<PathBuf>),
    File(PathBuf),
    /// What was open the last time.
    Session(Box<Session>),
    /// What another window has, and gives up.
    Taken(Takes),
    /// A saved layout's island, its agents started anew, its startup commands typed.
    Layout(Box<crate::layouts::Opened>),
}

/// What the last run left, for a window that is opened of it.
struct Before(Entity<Keeper>);

impl Left for Before {
    fn recalled(&mut self, pane: PaneId, name: &str, cx: &mut App) -> Option<Recalled> {
        self.0.update(cx, |left, cx| left.recall(pane, name, cx))
    }

    fn goes_on(&mut self, pane: &Entity<TerminalPane>, agent: &SavedAgent, cx: &mut App) {
        self.0.update(cx, |left, cx| left.goes_on(pane, agent, cx));
    }

    fn waits(
        &mut self,
        pane: &Entity<TerminalPane>,
        prompts: serde_json::Value,
        its: bool,
        cx: &mut App,
    ) {
        self.0.update(cx, |left, cx| left.waits(pane, prompts, its, cx));
    }
}

/// A window of the last time: what is in it, and where it is opened.
pub fn again(session: Session) -> (First, Where) {
    let place = session.window.clone().map(Where::There).unwrap_or_default();
    (First::Session(Box::new(session)), place)
}

pub fn window_options(place: &Where, cx: &App) -> WindowOptions {
    overterm_window::options(NAME, place, cx)
}

/// What a window of the app's is made of.
pub fn workspace(
    editing: &Editing,
    first: First,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Workspace {
    let configuration = &editing.configuration;
    let settings = configuration.read(cx).settings().clone();
    let isolated = editing.launch.platform.is_isolated();
    let host = Rc::new(editing.clone());
    let mut workspace = Workspace::new(host, settings, isolated, window, cx);
    // Before it takes a tab: the last of a window that goes with it isn't the
    // app's last.
    let this = cx.entity();
    editing.session.update(cx, |session, cx| session.follow(&this, cx));
    Told::follow(&editing.told, &this, window, cx);
    editing.agents.update(cx, |agents, cx| agents.follow(&this, cx));
    editing.turns.update(cx, |turns, cx| turns.follow(&this, cx));
    crate::learning::follow(window, cx);
    let settings = editing.settings.clone();
    let every = move |cx: &App| settings.read(cx).activity().every;
    editing.reads.follows_ports(window, every, cx);
    #[cfg(target_os = "macos")]
    editing.glance.update(cx, |glance, cx| glance.follow(&this, cx));
    match first {
        First::Terminal(directory) => {
            workspace.open_terminal(directory, Opening::Here, None, window, cx);
        }
        First::File(file) => {
            workspace.open_file(&file, window, cx);
        }
        First::Session(session) => {
            workspace.restore(&session, Before(editing.session.clone()), window, cx);
        }
        First::Taken(takes) => {
            takes.put_into(&mut workspace, window, cx);
        }
        First::Layout(opened) => {
            let crate::layouts::Opened { session, commands, is_left } = *opened;
            let fresh = crate::layouts::Fresh(editing.agents.clone());
            workspace.restore(&session, fresh, window, cx);
            let tabs: Vec<_> = workspace.tabs().iter().map(|it| it.id).collect();
            let panes = crate::layouts::panes_of(&workspace, &tabs);
            crate::layouts::start_commands(editing, commands, panes, is_left, cx);
        }
    }
    here::observe(configuration, window, cx, |workspace, configuration, window, cx| {
        let settings = configuration.read(cx).settings().clone();
        workspace.apply(&settings, window, cx);
    })
    .detach();
    here::subscribe(
        &editing.settings,
        window,
        cx,
        |workspace, settings, _: &Changed, window, cx| {
            let documents: Vec<_> =
                workspace.items().filter_map(|(_, it)| document_of(it)).collect();
            for document in documents {
                document.update(cx, |document, cx| document.prefer(settings, window, cx));
            }
            // What it asks for as it draws may be another.
            cx.notify();
        },
    )
    .detach();
    // The system's own may have been changed meanwhile, in its settings.
    let (settings, platform) = (editing.settings.clone(), editing.launch.platform.clone());
    cx.observe_window_activation(window, move |_, window, cx| {
        if window.is_window_active() {
            crate::appearance::moves(&settings, &platform, cx);
        }
    })
    .detach();
    Settings::speak_in(&editing.settings, window, cx);
    let configuration = configuration.clone();
    cx.observe_window_appearance(window, move |_, window, cx| {
        let appearance = window.appearance();
        configuration.update(cx, |configuration, cx| configuration.look(appearance, cx));
    })
    .detach();
    workspace
}

/// Another window; none when the system gave none.
pub fn open_window(
    editing: Editing,
    first: First,
    place: &Where,
    cx: &mut App,
) -> Task<Option<WindowHandle<Workspace>>> {
    let options = window_options(place, cx);
    let window = cx.open_window(options, move |window, cx| {
        crate::appearance::true_colors(window);
        cx.new(|cx| workspace(&editing, first, window, cx))
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let opened = window.await;
        if let Err(error) = &opened {
            eprintln!("overterm: no window could be opened: {error:#}");
        }
        let opened = opened.ok()?;
        // What it was to take is gone by now, or stayed where it was.
        let is_empty = opened.update(cx, |it, window, _| {
            let is_empty = it.tabs().is_empty();
            if is_empty {
                window.remove_window();
            }
            is_empty
        });
        is_empty.is_ok_and(|it| !it).then_some(opened)
    })
}

/// A place in another file, or that file: in the tab that has it, whichever
/// window that is in, or in one of its own beside the one that asks.
pub fn go_to(target: &Target, here: Option<WindowHandle<Workspace>>, cx: &mut App) {
    go_to_and(target, here, cx, |document, window, cx| document.go_to(target, window, cx));
}

/// The same, for the notes' panel, which counts lines from 0.
/// Opens a file as what it is, in the window that has it, or else the one in front.
pub fn open_in_front(file: &Path, cx: &mut App) {
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    go_to(&Target::File(file.to_owned()), front, cx);
}

fn open_at(file: &Path, line: usize, window: &mut Window, cx: &mut App) {
    let target = Target::Line { file: file.to_owned(), line: line + 1, column: Some(1) };
    let here = window.window_handle().downcast::<Workspace>();
    // Which window has it is looked for in all of them, this one too.
    cx.defer(move |cx| go_to(&target, here, cx));
}

fn go_to_and(
    target: &Target,
    here: Option<WindowHandle<Workspace>>,
    cx: &mut App,
    then: impl FnOnce(&mut Document, &mut Window, &mut Context<Document>),
) {
    // A server may know the file by another name than the person gave.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(target.file());
    let windows = overterm_window::windows(cx);
    let has = |it: &WindowHandle<Workspace>| {
        it.read(cx).is_ok_and(|it| it.items().any(|(_, it)| real(&it.file(cx)) == file))
    };
    let there = here.filter(has).or_else(|| windows.iter().copied().find(has));
    // The window that asked may be gone by now.
    let Some(window) = there.or(here).or(windows.first().copied()) else { return };
    let _ = window.update(cx, |workspace, window, cx| {
        if Some(window.window_handle()) != here.map(AnyWindowHandle::from) {
            window.activate_window();
        }
        let item = workspace.open_file(target.file(), window, cx);
        if let Some(document) = document_of(&item) {
            document.update(cx, |document, cx| then(document, window, cx));
        }
    });
}

/// The same, in its reading view: a link in another note's was followed.
pub fn read_at(
    file: &Path,
    anchor: Option<String>,
    here: Option<WindowHandle<Workspace>>,
    cx: &mut App,
) {
    go_to_and(&Target::File(file.to_owned()), here, cx, |document, window, cx| {
        document.read_at(anchor, window, cx);
    });
}

/// The same, in its text: a link in another note's text was followed.
pub fn write_at(
    file: &Path,
    anchor: Option<String>,
    here: Option<WindowHandle<Workspace>>,
    cx: &mut App,
) {
    go_to_and(&Target::File(file.to_owned()), here, cx, |document, window, cx| {
        document.write_at(anchor, window, cx);
    });
}

/// The text in front of a window, saved or not, and what is selected of it.
fn written_in_front(workspace: &Workspace, cx: &App) -> Option<Written> {
    document_of(workspace.front_item()?)?.read(cx).written(cx)
}

/// The text of a file where it is open, saved or not.
pub fn open_text(file: &Path, cx: &App) -> Option<String> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(file);
    overterm_window::windows(cx).into_iter().find_map(|window| {
        let workspace = window.read(cx).ok()?;
        let mut items = workspace.items().filter(|(_, it)| real(&it.file(cx)) == file);
        items.find_map(|(_, it)| Some(document_of(it)?.read(cx).written(cx)?.text))
    })
}

/// The checkouts that tabs are in: of the window in front first, and there of the tabs
/// nearest to the one in front, for a tab opens beside the one it comes from.
pub fn checkouts(cx: &App) -> Vec<PathBuf> {
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let mut windows = overterm_window::windows(cx);
    windows.sort_by_key(|it| Some(*it) != front);
    let mut found = Vec::new();
    for window in windows {
        let Ok(workspace) = window.read(cx) else { continue };
        let selected = workspace.tabs().selected_id();
        let at = workspace.tabs().iter().position(|it| Some(it.id) == selected).unwrap_or(0);
        let mut tabs: Vec<_> = workspace.tabs().iter().enumerate().collect();
        // Of two as near the one before it.
        tabs.sort_by_key(|(tab, _)| (tab.abs_diff(at), *tab));
        for (_, tab) in tabs {
            let top = workspace.checkout(tab).map(|it| it.top.clone());
            found.extend(top.filter(|it| !found.contains(it)));
        }
    }
    found
}

/// Changes the text of a file as an edit of it where it is open, in whatever window:
/// each that has changes not saved, or else one. False when it is open in none.
pub fn change_open(file: &Path, change: &dyn Fn(&str) -> String, cx: &mut App) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(file);
    let mut open = Vec::new();
    for window in overterm_window::windows(cx) {
        let _ = window.read_with(cx, |workspace, cx| {
            let own = workspace.items().filter(|(_, it)| real(&it.file(cx)) == file);
            let own = own.filter_map(|(_, it)| Some((document_of(it)?, it.is_unsaved(cx))));
            open.extend(own.map(|(document, is_unsaved)| (window, document, is_unsaved)));
        });
    }
    if open.iter().any(|it| it.2) {
        open.retain(|it| it.2);
    } else {
        open.truncate(1);
    }
    let mut is_done = false;
    for (window, document, _) in open {
        let changed = window.update(cx, |_, window, cx| {
            document.update(cx, |it, cx| it.change(change, window, cx))
        });
        is_done |= changed.unwrap_or(false);
    }
    is_done
}

/// Whether a file is open in another editor than the one that asks, in
/// whatever window.
pub fn is_open_elsewhere(file: &Path, asks: EntityId, cx: &App) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(file);
    let has = |item: &Rc<dyn Item>| {
        let document = document_of(item);
        let own = document.and_then(|it| it.read(cx).editor().map(Entity::entity_id));
        own != Some(asks) && real(&item.file(cx)) == file
    };
    let windows = overterm_window::windows(cx);
    let has =
        |it: &WindowHandle<Workspace>| it.read(cx).is_ok_and(|it| it.items().any(|it| has(it.1)));
    windows.iter().any(has)
}

#[cfg(test)]
pub(crate) mod tests;
