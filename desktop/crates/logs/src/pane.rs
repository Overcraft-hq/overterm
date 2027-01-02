//! A Logs tab: followed, filtered, colored by level — one source's (a
//! container's), or several merged (a compose project's services'). Its owner
//! hands it the lines and says whether they are followed; the pane keeps how
//! they are looked at, the errors strip and the pins.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyWindowHandle, ClickEvent, Context, Div, Entity, EventEmitter, Focusable as _, FontWeight,
    Pixels, Point, Render, SharedString, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_logs::errors::{self, AROUND, Entry as Error, Pin};
use overterm_logs::feed::LogFeed;
use overterm_logs::line::LogLine;
use overterm_window::{
    ChromeTheme, Entry, Icon, MenuItem, StatusDotKind, Workspace, button, color, push, status,
    status_dot, tip,
};

use crate::lines::{self, DRAWN, Least, Picked, Shown, Sought, Takes};

/// Whether the lines are followed, as the dot beside them says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Following {
    /// Nothing is asked for: the tab isn't shown, or there is nothing to follow.
    #[default]
    Idle,
    Opening,
    Following,
    /// It ended; why, in the owner's words.
    Stopped(String),
}

/// How a log is looked at, besides the words in its filter: kept by the pane,
/// or set by a page that keeps one for its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub least: Least,
    pub is_expression: bool,
    /// What matches is marked, and every line is shown.
    pub is_marked: bool,
    pub has_times: bool,
    pub wraps: bool,
    pub has_errors: bool,
    pub is_newest_first: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            least: Least::All,
            is_expression: false,
            is_marked: false,
            has_times: true,
            wraps: true,
            has_errors: false,
            is_newest_first: false,
        }
    }
}

/// What the pane tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogPaneEvent {
    /// Words to say for a moment: copied, written.
    Said(String),
    /// A command to type into a new terminal tab, for Return: Follow Logs in a Tab.
    Run(String),
    /// Return or Esc in an empty filter: the keyboard back to whoever had it.
    Leave,
}

pub struct LogPane {
    feed: LogFeed,
    /// Bumped when the lines are another source's: none of the old ones is
    /// taken for one of these, whatever their numbers are.
    begun: u64,
    following: Following,
    pub look: Look,
    filter: Entity<Field>,
    picked: Picked,
    pins: Vec<Pin>,
    theme: ChromeTheme,
    workspace: WeakEntity<Workspace>,
    own: AnyWindowHandle,
    /// The first word of its selectors: `docker` makes `docker.logs.filter`.
    id: SharedString,
    /// The merged feed's sources, and the one shown; `None`, every one's.
    sources: Vec<String>,
    source: Option<String>,
    /// What a source is called in the picker.
    noun: &'static str,
    terminal_command: Option<String>,
    /// Save As…: where it is offered, and the file's name. `None`: not offered.
    save: Option<(PathBuf, String)>,
    stopped_help: SharedString,
    _hears: Subscription,
}

impl EventEmitter<LogPaneEvent> for LogPane {}

impl LogPane {
    pub fn new(
        id: impl Into<SharedString>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter the log", cx));
        let _hears = here::subscribe(&filter, window, cx, Self::filter_said);
        Self {
            feed: LogFeed::new(),
            begun: 0,
            following: Following::Idle,
            look: Look::default(),
            filter,
            picked: Picked::default(),
            pins: Vec::new(),
            theme: ChromeTheme::default(),
            workspace,
            own: window.window_handle(),
            id: id.into(),
            sources: Vec::new(),
            source: None,
            noun: "service",
            terminal_command: None,
            save: None,
            stopped_help: "Nothing runs: its log is followed again when it starts".into(),
            _hears,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        cx.notify();
    }

    pub fn feed(&self) -> &LogFeed {
        &self.feed
    }

    /// Lines that came, after the others.
    pub fn append(&mut self, lines: Vec<LogLine>, cx: &mut Context<Self>) {
        self.feed.append(lines);
        cx.notify();
    }

    /// Lines that came, each where its time puts it (several sources').
    pub fn merge(&mut self, lines: Vec<LogLine>, cx: &mut Context<Self>) {
        self.feed.merge(lines);
        cx.notify();
    }

    /// Another source's lines from now on: the old ones, and their pins, gone.
    pub fn begin(&mut self, cx: &mut Context<Self>) {
        self.feed.clear();
        self.pins.clear();
        self.begun += 1;
        cx.notify();
    }

    pub fn following(&self) -> &Following {
        &self.following
    }

    pub fn set_following(&mut self, following: Following, cx: &mut Context<Self>) {
        if self.following != following {
            self.following = following;
            cx.notify();
        }
    }

    /// The merged feed's sources, for the picker; one no longer there is
    /// shown no more.
    pub fn set_sources(
        &mut self,
        sources: Vec<String>,
        noun: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.source.as_ref().is_some_and(|it| !sources.contains(it)) {
            self.source = None;
        }
        (self.sources, self.noun) = (sources, noun);
        cx.notify();
    }

    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    pub fn set_source(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        self.source = source;
        cx.notify();
    }

    /// What Follow Logs in a Tab types; `None`, it isn't offered.
    pub fn set_terminal_command(&mut self, command: Option<String>) {
        self.terminal_command = command;
    }

    /// Save As… offered, into `folder` first, as `name`.
    pub fn offer_save(&mut self, folder: PathBuf, name: String) {
        self.save = Some((folder, name));
    }

    pub fn set_stopped_help(&mut self, help: impl Into<SharedString>) {
        self.stopped_help = help.into();
    }

    pub fn filter(&self) -> &Entity<Field> {
        &self.filter
    }

    /// The keyboard to the filter, its words chosen.
    pub fn focus_filter(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.filter.focus_handle(cx), cx);
        self.filter.update(cx, |it, cx| it.select_all(cx));
    }

    pub fn pins(&self) -> &[Pin] {
        &self.pins
    }

    fn shown(&self, cx: &gpui::App) -> Shown {
        let sought = Sought {
            words: self.filter.read(cx).text().trim().to_owned(),
            is_expression: self.look.is_expression,
            is_marked: self.look.is_marked,
            least: self.look.least,
            source: self.source.clone(),
        };
        let (has_errors, is_newest_first) = (self.look.has_errors, self.look.is_newest_first);
        Shown { sought, has_errors, is_newest_first }
    }

    /// The lines the filter lets through, as they came, a line each: as
    /// plain text, its time, level, message and fields (Save As, Copy Lines).
    pub fn text(&self, cx: &gpui::App) -> String {
        let takes = Takes::new(&self.shown(cx).sought);
        let lines = self.feed.lines().iter().filter(|line| takes.takes(line));
        lines.map(|line| line.plain() + "\n").collect()
    }

    /// The messages of the lines shown now, top to bottom.
    pub fn shown_lines(&mut self, cx: &gpui::App) -> Vec<String> {
        let shown = self.shown(cx);
        self.picked.turn(&self.feed, self.begun, &shown);
        self.picked.rows.iter().map(|it| it.message().to_owned()).collect()
    }

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => cx.notify(),
            FieldEvent::Entered(_) => cx.emit(LogPaneEvent::Leave),
            FieldEvent::Escaped if !field.read(cx).text().is_empty() => {
                field.update(cx, |it, cx| it.set_text("", cx));
                cx.notify();
            }
            FieldEvent::Escaped => cx.emit(LogPaneEvent::Leave),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        let _ = self.workspace.update(cx, |it, cx| it.copy(text, cx));
        cx.emit(LogPaneEvent::Said("Copied.".into()));
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some((folder, name)) = self.save.clone() else { return };
        let text = self.text(cx);
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = asked.await else { return };
            let written = {
                let path = path.clone();
                cx.background_executor().spawn(async move { std::fs::write(path, text) }).await
            };
            let says = match written {
                Ok(()) => format!("Written to {}.", path.display()),
                Err(error) => format!("{} couldn't be written: {error}.", path.display()),
            };
            let _ = this.update(cx, |_, cx| cx.emit(LogPaneEvent::Said(says)));
        })
        .detach();
    }

    /// Nothing of what is there stays, and what comes is shown.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.feed.clear();
        cx.notify();
    }

    fn pin(&mut self, pin: Option<Pin>, cx: &mut Context<Self>) {
        if let Some(pin) = pin {
            self.pins = errors::adding(pin, &self.pins);
            cx.notify();
        }
    }

    /// With the lines around it, as they are now.
    pub fn pin_error(&mut self, entry: &Error, cx: &mut Context<Self>) {
        let pin = errors::pin(entry, self.feed.lines(), AROUND);
        self.pin(pin, cx);
    }

    /// A menu at a place in the window, for one who hears of it without the window.
    fn open_menu(&self, entries: Vec<Entry>, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (own, workspace) = (self.own, self.workspace.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            });
        });
    }

    fn entry(
        label: impl Into<SharedString>,
        is_chosen: bool,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Entry {
        let pane = cx.weak_entity();
        let item = MenuItem::new(label, move |_, cx| {
            let _ = pane.update(cx, |it, cx| does(it, cx));
        });
        item.checked(is_chosen).into()
    }

    /// The menu of one line.
    fn ask_of_line(&mut self, id: u64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(place) = self.feed.ids().iter().position(|it| *it == id) else { return };
        let Some(line) = self.feed.lines().get(place).map(LogLine::plain) else { return };
        let pin = errors::pin_text(&line);
        let copy = Self::entry("Copy Line", false, cx, move |this, cx| {
            this.copy(line.clone(), cx);
        });
        let pin = Self::entry("Pin Above the Log", false, cx, move |this, cx| {
            this.pin(pin.clone(), cx);
        });
        self.open_menu(vec![copy, pin], at, cx);
    }

    /// The `…` menu's entries.
    pub fn more_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let look = self.look;
        let turn = |label: &'static str, is_on: bool, turns: fn(&mut Look)| {
            Self::entry(label, is_on, cx, move |this, cx| {
                turns(&mut this.look);
                cx.notify();
            })
        };
        let mut all = vec![
            turn("Wrap Lines", look.wraps, |it| it.wraps = !it.wraps),
            turn("Timestamps", look.has_times, |it| it.has_times = !it.has_times),
            turn("Newest First", look.is_newest_first, |it| {
                it.is_newest_first = !it.is_newest_first;
            }),
            Entry::Line,
            Self::entry("Copy Lines", false, cx, |this, cx| {
                let text = this.text(cx);
                this.copy(text, cx);
            }),
        ];
        if self.save.is_some() {
            all.push(Self::entry("Save As…", false, cx, Self::save));
        }
        all.push(Self::entry("Clear", false, cx, Self::clear));
        if let Some(command) = self.terminal_command.clone() {
            all.push(Self::entry("Follow Logs in a Tab", false, cx, move |_, cx| {
                cx.emit(LogPaneEvent::Run(command.clone()));
            }));
        }
        all
    }

    fn choose(&self, entries: Vec<Entry>, event: &ClickEvent, cx: &mut Context<Self>) {
        self.open_menu(entries, event.position(), cx);
    }

    fn picks(
        &self,
        id: &'static str,
        words: impl Into<SharedString>,
        help: impl Into<SharedString>,
        cx: &mut Context<Self>,
        entries: impl Fn(&Self, &Context<Self>) -> Vec<Entry> + 'static,
    ) -> gpui::Stateful<Div> {
        let words: SharedString = words.into();
        let theme = self.theme;
        let selector = format!("{}.logs.{id}", self.id);
        div()
            .id(id)
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(words.clone())
            .flex()
            .flex_none()
            .items_center()
            .h(px(22.0))
            .max_w(px(180.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .text_size(px(11.0))
            .text_color(theme.text2)
            .bg(theme.icon)
            .hover(move |it| it.bg(theme.row_hovered))
            .child(div().truncate().child(format!("{words} ▾")))
            .tooltip(tip(help, &theme))
            .on_click(cx.listener(move |this, event, _, cx| {
                let entries = entries(this, cx);
                this.choose(entries, event, cx);
            }))
    }

    fn errors_drawn(&self, all: &[Error], cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let strip = div().flex_none().border_b_1().border_color(theme.border);
        let selector = format!("{}.logs.errors", self.id);
        let strip = strip.debug_selector(move || selector.clone());
        if all.is_empty() {
            let none = "No error-level lines in what is kept of the log.";
            let none = div().px(px(12.0)).py(px(6.0)).text_size(px(11.0)).child(none);
            return strip.child(none.text_color(theme.text3));
        }
        let red = color(status::FAILED);
        let each = all.iter().enumerate().map(|(at, entry)| {
            let (label, of) = (entry.label(), entry.clone());
            let label = (!label.is_empty()).then(|| {
                let label = div().text_size(px(10.0)).text_color(red).child(label);
                label.font_weight(FontWeight::SEMIBOLD)
            });
            let id = SharedString::from(format!("error {at}"));
            let words = div().truncate().font_family(overterm_fonts::TEXT);
            let words = words.text_size(px(11.0)).text_color(theme.text);
            div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .role(Role::Button)
                .flex_none()
                .max_w(px(260.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(red.opacity(0.1))
                .hover(move |it| it.bg(red.opacity(0.2)))
                .tooltip(tip("Pin it above the log, with the lines around it", theme))
                .on_click(cx.listener(move |this, _, _, cx| this.pin_error(&of, cx)))
                .children(label)
                .child(words.child(cut(&entry.line.message).replace('\n', " ")))
        });
        let row = div().id("errors").flex().gap(px(6.0)).px(px(12.0)).py(px(6.0));
        strip.child(row.overflow_x_scroll().children(each))
    }

    fn pins_drawn(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let theme = &self.theme;
        let pin = |(at, pin): (usize, &Pin)| {
            let title = div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD);
            let title = title.text_color(theme.text2).child(pin.title.clone());
            let id = SharedString::from(format!("unpin {at}"));
            let gone = button(id, Icon::CLOSE, px(18.0), "Unpin", theme);
            let gone = gone.on_click(cx.listener(move |this, _, _, cx| {
                if at < this.pins.len() {
                    this.pins.remove(at);
                }
                cx.notify();
            }));
            let lines = div().id(("pinned", at)).max_h(px(120.0)).overflow_y_scroll();
            let lines = lines.children(
                pin.lines
                    .iter()
                    .enumerate()
                    .map(|(line, it)| pinned(it, pin.marked == Some(line), theme)),
            );
            let head = div().flex().items_center().child(title).child(div().flex_1()).child(gone);
            let pin = div().flex_none().flex().flex_col().gap(px(3.0)).px(px(12.0)).py(px(6.0));
            pin.border_b_1().border_color(theme.border).child(head).child(lines)
        };
        self.pins.iter().enumerate().map(pin).collect()
    }

    fn turns(
        &self,
        words: &'static str,
        id: &'static str,
        is_on: bool,
        help: &'static str,
    ) -> gpui::Stateful<Div> {
        let selector = format!("{}.logs.{id}", self.id);
        let turns = push(words, is_on, &self.theme).debug_selector(move || selector.clone());
        turns.h(px(22.0)).px(px(7.0)).aria_selected(is_on).tooltip(tip(help, &self.theme))
    }

    fn dot(&self) -> gpui::Stateful<Div> {
        let theme = &self.theme;
        let (words, ink, help): (&str, _, SharedString) = match &self.following {
            Following::Following => {
                ("Following", color(status::DONE), "New lines appear as they are written".into())
            }
            Following::Opening => ("Opening…", theme.text3, "Opening the log".into()),
            Following::Idle => ("Stopped", theme.text3, self.stopped_help.clone()),
            Following::Stopped(why) => ("Stopped", theme.text3, why.clone().into()),
        };
        let kind = match &self.following {
            Following::Following => StatusDotKind::Good,
            Following::Opening => StatusDotKind::Pending,
            Following::Idle | Following::Stopped(_) => StatusDotKind::Idle,
        };
        let selector = format!("{}.logs.following", self.id);
        div()
            .id("following")
            .debug_selector(move || selector.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .aria_label(words)
            .tooltip(tip(help, theme))
            .child(status_dot(kind, ink, px(7.0), theme))
            .child(div().text_color(theme.text3).child(words))
    }
}

fn cut(line: &str) -> String {
    line.chars().take(DRAWN).collect()
}

fn pinned(line: &str, is_marked: bool, theme: &ChromeTheme) -> Div {
    let row = div().font_family(overterm_fonts::TEXT).text_size(px(11.0));
    let row = row.line_height(px(16.0)).child(cut(line));
    match is_marked {
        true => row.text_color(theme.text).bg(color(status::FAILED).opacity(0.1)),
        false => row.text_color(theme.text2),
    }
}

/// What the pane says in place of its lines: none at all, or none from the
/// source picked. `None`: the lines.
pub fn note(lines: usize, shown: usize, sought: &Sought, following: &Following) -> Option<String> {
    if lines == 0 {
        return Some(match following {
            Following::Following | Following::Opening => "Nothing written yet.".into(),
            _ => "No logs.".into(),
        });
    }
    if shown > 0 {
        return None;
    }
    Some(match &sought.source {
        Some(source) if sought.words.is_empty() && sought.least == Least::All => {
            format!("Nothing from {source} yet.")
        }
        Some(source) => format!("Nothing from {source} matches."),
        None => "No line matches.".into(),
    })
}

fn alone(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    let words = div().max_w(px(380.0)).text_center().text_color(theme.text2).child(words.into());
    div().size_full().flex().flex_col().items_center().justify_center().child(words)
}

fn bar(theme: &ChromeTheme) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(4.0))
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .text_color(theme.text3)
}

impl Render for LogPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let shown = self.shown(cx);
        self.picked.turn(&self.feed, self.begun, &shown);
        let look = self.look;
        let pane = cx.weak_entity();
        let asks: lines::Asks = Rc::new(move |id, at, cx| {
            let _ = pane.update(cx, |it, cx| it.ask_of_line(id, at, cx));
        });
        let count = self.feed.lines().len();
        let picked = self.picked.rows.len();
        let (is_at_end, is_wrong) = (self.picked.is_at_end(look.wraps), self.picked.takes.is_wrong);
        let lines = match note(count, picked, &shown.sought, &self.following) {
            Some(note) => alone(note, &theme).into_any_element(),
            None => lines::drawn(&self.picked, look.has_times, look.wraps, asks, &theme),
        };
        let errors = self.picked.errors.clone();
        let levels = self.picks(
            "levels",
            look.least.title(),
            "Lines shown: all, warnings and errors (stderr's unlevelled lines too), or errors",
            cx,
            |this, cx| {
                let least = this.look.least;
                let all = Least::ALL.into_iter();
                all.map(|it| {
                    Self::entry(it.title(), it == least, cx, move |this, cx| {
                        this.look.least = it;
                        cx.notify();
                    })
                })
                .collect()
            },
        );
        let sources = (self.sources.len() > 1).then(|| {
            let noun = self.noun;
            let words = self.source.clone().unwrap_or_else(|| format!("All {noun}s"));
            let help = format!("One {noun}'s lines, or all of them merged");
            self.picks("service", words, help, cx, move |this, cx| {
                let shown = this.source.clone();
                let all = Self::entry(format!("All {noun}s"), shown.is_none(), cx, |this, cx| {
                    this.set_source(None, cx);
                });
                let each = this.sources.iter().map(|it| {
                    let source = it.clone();
                    Self::entry(it.clone(), shown.as_ref() == Some(it), cx, move |this, cx| {
                        this.set_source(Some(source.clone()), cx);
                    })
                });
                std::iter::once(all).chain(each).collect()
            })
        });
        let words = match picked == count {
            true => format!("{count} lines"),
            false => format!("{picked} of {count} lines"),
        };
        let to = if look.is_newest_first { "To the Newest" } else { "To the End" };
        let end = (!is_at_end && picked > 0).then(|| {
            push(to, false, &theme).h(px(22.0)).on_click(cx.listener(|this, _, _, cx| {
                this.picked.to_the_newest();
                cx.notify();
            }))
        });
        let more = button("log menu", Icon::MENU, px(22.0), "More", &theme);
        let more = more.on_click(cx.listener(|this, event, _, cx| {
            let entries = this.more_entries(cx);
            this.choose(entries, event, cx);
        }));
        let help = match look.is_expression {
            true => "A regular expression, case aside. Click for plain text",
            false => "Plain text. Click for a regular expression",
        };
        let expression = self.turns(".*", "regex", look.is_expression, help);
        let expression = expression.on_click(cx.listener(|this, _, _, cx| {
            this.look.is_expression = !this.look.is_expression;
            cx.notify();
        }));
        let help = match look.is_marked {
            true => "Matches are marked, every line shown. Click to show only them",
            false => "Only matching lines. Click to mark them instead",
        };
        let marks = self.turns("Mark", "highlight", look.is_marked, help);
        let marks = marks.on_click(cx.listener(|this, _, _, cx| {
            this.look.is_marked = !this.look.is_marked;
            cx.notify();
        }));
        let help = "The newest errors, by source and time. Press one to pin it with the lines \
            around it";
        let newest = self.turns("Errors", "errorsButton", look.has_errors, help);
        let newest = newest.on_click(cx.listener(|this, _, _, cx| {
            this.look.has_errors = !this.look.has_errors;
            cx.notify();
        }));
        let errors = look.has_errors.then(|| self.errors_drawn(&errors, cx));
        let pins = self.pins_drawn(cx);
        let selector = format!("{}.logs.filter", self.id);
        let tools = bar(&theme)
            .child(
                overterm_resource_list::filter_box(&self.filter, Icon::SEARCH, &theme)
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(90.0)),
            )
            .children(is_wrong.then(|| {
                let wrong = div().flex_none().text_color(color(status::FAILED));
                wrong.child("Not a regular expression")
            }))
            .child(expression)
            .child(marks)
            .child(levels)
            .children(sources)
            .child(newest)
            .child(self.dot())
            .children(end)
            .child(div().flex_none().child(words))
            .child(more);
        let selector = format!("{}.text", self.id);
        div().size_full().flex().flex_col().child(tools).children(errors).children(pins).child(
            div()
                .flex_1()
                .min_h_0()
                .py(px(6.0))
                .debug_selector(move || selector.clone())
                .child(lines),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use overterm_logs::line::{Level, LogLine};

    use super::*;

    fn line(second: u8, source: &str, level: Option<Level>, words: &str) -> LogLine {
        let stamp = format!("2026-10-27T10:00:0{second}Z");
        let mut line = LogLine::new(Some(&stamp), level, words);
        line.source = Some(source.into());
        line
    }

    fn pane(cx: &mut TestAppContext) -> (Entity<LogPane>, VisualTestContext) {
        let (pane, cx) = cx.add_window_view(|window, cx| {
            LogPane::new("docker", WeakEntity::new_invalid(), window, cx)
        });
        (pane, cx.clone())
    }

    #[gpui::test]
    fn a_source_a_level_and_words_pick_the_lines(cx: &mut TestAppContext) {
        let (pane, mut cx) = pane(cx);
        let cx = &mut cx;
        pane.update(cx, |it, cx| {
            it.merge(
                vec![line(1, "web", None, "up"), line(2, "db", Some(Level::Error), "down")],
                cx,
            );
            it.set_sources(vec!["web".into(), "db".into()], "service", cx);
        });
        let shown = |cx: &mut VisualTestContext| pane.update(cx, |it, cx| it.shown_lines(cx));
        assert_eq!(shown(cx), ["up", "down"]);
        pane.update(cx, |it, cx| it.set_source(Some("db".into()), cx));
        assert_eq!(shown(cx), ["down"]);
        pane.update(cx, |it, cx| {
            it.set_source(None, cx);
            it.look.least = Least::Errors;
        });
        assert_eq!(shown(cx), ["down"]);
        pane.update(cx, |it, cx| {
            it.look.least = Least::All;
            it.filter.update(cx, |it, cx| it.set_text("U", cx));
        });
        assert_eq!(shown(cx), ["up"], "case aside");
        pane.update(cx, |it, _| it.look.is_marked = true);
        assert_eq!(shown(cx), ["up", "down"], "marked, every line shown");
        let text = pane.update(cx, |it, cx| it.text(cx));
        assert_eq!(text, "2026-10-27T10:00:01Z up\n2026-10-27T10:00:02Z ERROR down\n");
        // A source gone is shown no more.
        pane.update(cx, |it, cx| {
            it.set_source(Some("db".into()), cx);
            it.set_sources(vec!["web".into()], "service", cx);
        });
        assert_eq!(pane.read_with(cx, |it, _| it.source().map(str::to_owned)), None);
    }

    #[gpui::test]
    fn another_source_takes_the_lines_and_the_pins_away(cx: &mut TestAppContext) {
        let (pane, mut cx) = pane(cx);
        let cx = &mut cx;
        pane.update(cx, |it, cx| {
            it.append(vec![line(1, "web", Some(Level::Error), "boom")], cx);
            let entry = errors::recent(it.feed().lines(), 1).remove(0);
            it.pin_error(&entry, cx);
        });
        assert_eq!(pane.read_with(cx, |it, _| it.pins().len()), 1);
        pane.update(cx, |it, cx| it.begin(cx));
        assert_eq!(pane.read_with(cx, |it, _| (it.feed().lines().len(), it.pins().len())), (0, 0));
    }

    #[gpui::test]
    fn its_menu_offers_saving_and_a_tab_only_when_given(cx: &mut TestAppContext) {
        let (pane, mut cx) = pane(cx);
        let cx = &mut cx;
        let count =
            |cx: &mut VisualTestContext| pane.update(cx, |it, cx| it.more_entries(cx).len());
        assert_eq!(count(cx), 6, "wrap, times, newest first, a line, copy, clear");
        pane.update(cx, |it, _| {
            it.offer_save("/tmp".into(), "web.log".into());
            it.set_terminal_command(Some("docker logs -f web".into()));
        });
        assert_eq!(count(cx), 8);
    }

    #[test]
    fn what_stands_in_place_of_the_lines() {
        let sought = Sought::default();
        assert_eq!(
            note(0, 0, &sought, &Following::Following).as_deref(),
            Some("Nothing written yet.")
        );
        assert_eq!(note(0, 0, &sought, &Following::Idle).as_deref(), Some("No logs."));
        assert_eq!(note(3, 3, &sought, &Following::Idle), None);
        assert_eq!(note(3, 0, &sought, &Following::Idle).as_deref(), Some("No line matches."));
        let web = Sought { source: Some("web".into()), ..Sought::default() };
        assert_eq!(note(3, 0, &web, &Following::Idle).as_deref(), Some("Nothing from web yet."));
        let words = Sought { words: "x".into(), ..web };
        assert_eq!(
            note(3, 0, &words, &Following::Idle).as_deref(),
            Some("Nothing from web matches.")
        );
    }
}
