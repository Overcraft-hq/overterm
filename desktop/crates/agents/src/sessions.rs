//! The conversations of the repository that the tab in front is in: the newest first, the
//! ones that a few words are in, and which of them a tab has now. Going on with one is the
//! app's ([`Lists::goes_on`]), and reading one is the view at the right.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Pixels, Point,
    ScrollStrategy, Subscription, Task, UniformListScrollHandle, WeakEntity, Window, prelude::*,
};
use overterm_agents::conversations::{Filter, Listed, Listing, PAGE};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::TabId;
use overterm_window::{
    About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, REVEAL, Stands, Workspace,
};

use crate::cards::Stops;
use crate::transcript::{SESSION, Session, Transcript};

pub static SESSIONS: About = About {
    id: "sessions",
    name: "Sessions",
    icon: Icon::BACK_IN_TIME,
    key: None,
    stands: Stands::Beside,
    commands: &[],
};

/// A conversation that goes on writes to its log all the time, and one row of it is enough
/// to say so.
const EVERY: Duration = Duration::from_secs(10);

/// What there is for a folder.
#[derive(Clone, Default)]
pub struct Read {
    /// As it is called over the list: the repository, or the folder.
    pub name: String,
    /// The worktrees whose conversations these are, or the folder alone.
    pub places: Vec<PathBuf>,
    pub listing: Listing,
    /// The tab that each of the listed runs in.
    pub tabs: Vec<Option<TabId>>,
}

/// The app's part: it knows the worktrees, what runs, and how an agent is started.
pub trait Lists: 'static {
    /// Off: nothing is read.
    fn is_on(&self, cx: &App) -> bool;
    fn read(&self, folder: PathBuf, most: usize, stop: Arc<AtomicBool>, cx: &mut App)
    -> Task<Read>;
    /// To the tab it runs in, or on with it in a new one. Which of both it is is read again.
    fn goes_on(&self, it: Listed, in_new_tab: bool, window: &mut Window, cx: &mut App);
}

/// The list in the sidebar and the conversation at the right, as a window has them.
pub fn earlier(
    lists: Rc<dyn Lists>,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> (Sessions, Session) {
    let workspace = cx.weak_entity();
    let transcript = cx.new(|cx| Transcript::new(workspace.clone(), lists.clone(), cx));
    let list = cx.new(|cx| List::new(workspace, lists, transcript.clone(), window, cx));
    (Sessions(list), Session(transcript))
}

/// The panel as a window has it.
pub struct Sessions(pub(crate) Entity<List>);

impl Panel for Sessions {
    fn about(&self) -> &'static About {
        &SESSIONS
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}

/// How a conversation is known from one reading to the next: opencode's names are its own.
type Name = (overterm_agents::card::Agent, String);

pub(crate) fn name_of(it: &Listed) -> Name {
    (it.agent, it.id.clone())
}

pub(crate) struct List {
    workspace: WeakEntity<Workspace>,
    pub lists: Rc<dyn Lists>,
    transcript: Entity<Transcript>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub filter: Entity<Field>,
    pub words: Filter,
    pub folder: Option<PathBuf>,
    pub is_shown: bool,
    most: usize,
    /// None until it was read once for this folder.
    pub read: Option<Read>,
    /// Those of `read` that the filter keeps.
    pub kept: Vec<usize>,
    /// The row the keyboard is at.
    pub lead: Option<Name>,
    looking: Option<(Task<()>, Stops)>,
    pub is_reading: bool,
    _typing: Subscription,
}

impl List {
    fn new(
        workspace: WeakEntity<Workspace>,
        lists: Rc<dyn Lists>,
        transcript: Entity<Transcript>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter sessions", cx));
        Self {
            workspace,
            lists,
            transcript,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            _typing: here::subscribe(&filter, window, cx, Self::typed),
            filter,
            words: Filter::default(),
            folder: None,
            is_shown: false,
            most: PAGE,
            read: None,
            kept: Vec::new(),
            lead: None,
            looking: None,
            is_reading: false,
        }
    }

    fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.filter.update(cx, |field, _| field.colors = colors);
        cx.notify();
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        self.look(cx);
    }

    fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        if self.folder != front.directory {
            self.folder.clone_from(&front.directory);
            self.most = PAGE;
            self.look(cx);
        }
    }

    pub fn show_older(&mut self, cx: &mut Context<Self>) {
        self.most += PAGE;
        self.look(cx);
    }

    /// Reads now, and again for as long as the panel is on screen. What is there stands
    /// until there is something else.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        (self.looking, self.is_reading) = (None, false);
        let folder = self.folder.clone().filter(|_| self.lists.is_on(cx));
        let Some(folder) = folder.filter(|_| self.is_shown) else {
            // What was read is of another folder, or is no longer to be read.
            self.read = None;
            self.kept.clear();
            return cx.notify();
        };
        self.is_reading = true;
        let stops = Stops::default();
        let stop = stops.0.clone();
        let looking = cx.spawn(async move |this, cx| {
            loop {
                let read = this.update(cx, |this, cx| {
                    let lists = this.lists.clone();
                    lists.read(folder.clone(), this.most, stop.clone(), cx)
                });
                let Ok(read) = read else { return };
                let read = read.await;
                if this.update(cx, |this, cx| this.take(read, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(EVERY).await;
            }
        });
        self.looking = Some((looking, stops));
        cx.notify();
    }

    fn take(&mut self, read: Read, cx: &mut Context<Self>) {
        self.is_reading = false;
        self.read = Some(read);
        self.keep(cx);
    }

    /// Which of them the filter keeps.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let all = self.read.iter().flat_map(|it| &it.listing.conversations);
        let kept = all.enumerate().filter(|it| self.words.keeps(it.1)).map(|it| it.0);
        self.kept = kept.collect();
        let lead = self.lead.take();
        self.lead = lead.filter(|lead| self.shown().any(|it| name_of(it) == *lead));
        cx.notify();
    }

    fn shown(&self) -> impl Iterator<Item = &Listed> {
        let all = self.read.as_ref().map(|it| it.listing.conversations.as_slice());
        let all = all.unwrap_or_default();
        self.kept.iter().filter_map(|at| all.get(*at))
    }

    pub fn at(&self, row: usize) -> Option<&Listed> {
        self.read.as_ref()?.listing.conversations.get(*self.kept.get(row)?)
    }

    /// The tab it runs in, by the last reading.
    pub fn tab(&self, row: usize) -> Option<TabId> {
        *self.read.as_ref()?.tabs.get(*self.kept.get(row)?)?
    }

    /// Where it was started, by the worktree's own name and what is below that.
    pub fn place(&self, it: &Listed) -> String {
        let folder = std::path::Path::new(&it.folder);
        let places = self.read.iter().flat_map(|it| &it.places);
        let of = places.filter(|place| folder.starts_with(place));
        let last =
            |it: &std::path::Path| it.file_name().map(|name| name.to_string_lossy().into_owned());
        // One worktree may be in another's folder: the nearest is its own.
        let Some(place) = of.max_by_key(|place| place.components().count()) else {
            return last(folder).unwrap_or_else(|| it.folder.clone());
        };
        let name = last(place).unwrap_or_else(|| place.display().to_string());
        match folder.strip_prefix(place) {
            Ok(rest) if !rest.as_os_str().is_empty() => format!("{name}/{}", rest.display()),
            _ => name,
        }
    }

    // What the person does.

    fn typed(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                self.words = Filter::new(field.read(cx).text());
                self.keep(cx);
            }
            // On to what it found.
            FieldEvent::Entered(_) => {
                window.focus(&self.focus, cx);
                if self.lead.is_none() {
                    self.walk(1, cx);
                }
            }
            FieldEvent::Escaped => {
                self.clear_filter(cx);
                window.focus(&self.focus, cx);
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.filter.update(cx, |it, cx| it.set_text("", cx));
        self.words = Filter::default();
        self.keep(cx);
    }

    fn lead_row(&self) -> Option<usize> {
        let lead = self.lead.as_ref()?;
        self.shown().position(|it| name_of(it) == *lead)
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.kept.len().checked_sub(1);
        // The first key only shows where it is.
        let to = match (self.lead_row(), last) {
            (_, None) => return,
            (None, _) => 0,
            (Some(at), Some(last)) => at.saturating_add_signed(by).min(last),
        };
        self.lead = self.at(to).map(name_of);
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let is_shifted = modifiers.shift;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        let row = self.lead_row();
        match event.keystroke.key.as_str() {
            "up" => self.walk(-1, cx),
            "down" => self.walk(1, cx),
            "home" => self.walk(isize::MIN, cx),
            "end" => self.walk(isize::MAX, cx),
            "enter" => match row {
                Some(row) => self.goes_on(row, is_shifted, window, cx),
                None => return,
            },
            "space" => match row {
                Some(row) => self.shows(row, window, cx),
                None => return,
            },
            "m" | "f10" if event.keystroke.key == "m" || is_shifted => {
                let Some(row) = row else { return };
                let at = self.place_of(row);
                self.menu(row, at, window, cx);
            }
            "/" => {
                let focus = self.filter.focus_handle(cx);
                window.focus(&focus, cx);
            }
            "escape" if !self.words.is_empty() => self.clear_filter(cx),
            "escape" => {
                let workspace = self.workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.focus_front(window, cx));
                });
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Under the row the keyboard is at, where its menu opens.
    fn place_of(&self, row: usize) -> Point<Pixels> {
        let state = self.scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        let offset = state.base_handle.offset().y;
        let below = crate::earlier_view::ROW * (row + 1) as f32;
        let y = (bounds.top() + offset + below).clamp(bounds.top(), bounds.bottom());
        gpui::point(bounds.left() + gpui::px(24.0), y)
    }

    pub fn goes_on(
        &mut self,
        row: usize,
        in_new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(it) = self.at(row).cloned() else { return };
        self.lead = Some(name_of(&it));
        let lists = self.lists.clone();
        window.defer(cx, move |window, cx| lists.goes_on(it, in_new_tab, window, cx));
        cx.notify();
    }

    /// Reads it at the right.
    pub fn shows(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(it) = self.at(row).cloned() else { return };
        self.lead = Some(name_of(&it));
        let place = self.place(&it);
        self.transcript.update(cx, |transcript, cx| transcript.open(it, place, cx));
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace
                .update(cx, |it, cx| it.show_aside_from(SESSIONS.id, SESSION.id, window, cx));
        });
        cx.notify();
    }

    pub fn menu(
        &mut self,
        row: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(it) = self.at(row).cloned() else { return };
        self.lead = Some(name_of(&it));
        // By its name: another may stand in that row by the time one is chosen.
        let does = |label: &str, does: fn(&mut Self, usize, &mut Window, &mut Context<Self>)| {
            let (list, name) = (cx.weak_entity(), name_of(&it));
            MenuItem::new(label.to_owned(), move |window, cx| {
                let _ = list.update(cx, |list, cx| {
                    let row = list.shown().position(|it| name_of(it) == name);
                    if let Some(row) = row {
                        does(list, row, window, cx);
                    }
                });
            })
        };
        let goes = if self.tab(row).is_some() { "Go to Its Tab" } else { "Resume" };
        let mut entries: Vec<Entry> = vec![
            does(goes, |it, row, window, cx| it.goes_on(row, false, window, cx)).into(),
            does("Resume in a New Tab", |it, row, window, cx| it.goes_on(row, true, window, cx))
                .into(),
            does("Show Transcript", Self::shows).into(),
            Entry::Line,
        ];
        let id = it.id.clone();
        let workspace = self.workspace.clone();
        let copies = workspace.clone();
        let copy = MenuItem::new("Copy Session ID", move |_, cx| {
            let _ = copies.update(cx, |it, cx| it.copy(id.clone(), cx));
        });
        entries.push(copy.into());
        if let Some(log) = it.log {
            entries.push(MenuItem::new(REVEAL, move |_, cx| cx.reveal_path(&log)).into());
        }
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
        cx.notify();
    }
}
