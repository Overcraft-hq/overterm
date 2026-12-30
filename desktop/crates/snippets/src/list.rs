//! The list in the sidebar: the repository's snippets under their groups, or why there are
//! none, then yours; a filter over both; a row run by a press or Return, its menu by a
//! right press or `m`.

use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Render, Subscription,
    Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_resource_list::filter_box;
use overterm_snippets::repo::{self, RELATIVE_PATH, RepoSnippet, grouped};
use overterm_snippets::{Snippet, matching};
use overterm_window::{ChromeTheme, Entry, Front, Icon, MenuItem, Workspace, button, panel_header};

use crate::{Kept, checkout_of, mine_shown};

const ROW: Pixels = px(40.0);

/// One of yours, dragged onto another.
#[derive(Clone, Debug)]
pub(crate) struct Dragged {
    id: String,
    name: String,
    theme: ChromeTheme,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(self.theme.menu)
            .border_1()
            .border_color(self.theme.border)
            .text_size(px(12.0))
            .text_color(self.theme.text)
            .child(self.name.clone())
    }
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Heading(String),
    Group(String),
    Note { text: String, warning: bool },
    Theirs(RepoSnippet),
    Mine(Snippet),
}

impl Line {
    /// The same row the next time: none for what can't be run.
    fn key(&self) -> Option<String> {
        match self {
            Line::Theirs(it) => Some(format!("repo:{}", it.name)),
            Line::Mine(it) => Some(it.id.clone()),
            _ => None,
        }
    }

    fn command(&self) -> Option<&str> {
        match self {
            Line::Theirs(it) => Some(&it.command),
            Line::Mine(it) => Some(&it.command),
            _ => None,
        }
    }
}

pub struct List {
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) kept: Entity<Kept>,
    theme: ChromeTheme,
    pub(crate) focus: FocusHandle,
    filter: Entity<Field>,
    is_shown: bool,
    folder: Option<PathBuf>,
    /// The checkout of the tab in front, and what its file holds once read.
    root: Option<PathBuf>,
    read: Option<repo::Read>,
    reading: Option<Task<()>>,
    /// The row the keyboard is at.
    lead: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl List {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        kept: Entity<Kept>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter snippets", cx));
        let typing = here::subscribe(&filter, window, cx, Self::typed);
        let changes = cx.observe(&kept, |_, _, cx| cx.notify());
        Self {
            workspace,
            kept,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            folder: None,
            root: None,
            read: None,
            reading: None,
            lead: None,
            _subscriptions: vec![typing, changes],
        }
    }

    pub(crate) fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        self.filter.update(cx, |field, _| field.colors = colors);
        cx.notify();
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            // Edited by hand meanwhile, perhaps.
            self.kept.update(cx, |it, cx| it.reload(cx));
        }
        self.look(cx);
    }

    pub(crate) fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        if self.folder != front.directory {
            self.folder.clone_from(&front.directory);
            self.look(cx);
        }
    }

    /// The repository's file, read beside the interface while the panel shows.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            self.reading = None;
            return;
        }
        let folder = self.folder.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let root = folder.as_deref().and_then(checkout_of)?;
                    let read = repo::read(&root);
                    Some((root, read))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                (this.root, this.read) =
                    read.map_or((None, None), |(root, read)| (Some(root), Some(read)));
                cx.notify();
            });
        }));
    }

    fn typed(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => cx.notify(),
            FieldEvent::Entered(_) => {
                window.focus(&self.focus, cx);
                if self.lead.is_none() {
                    self.walk(1, cx);
                }
            }
            FieldEvent::Escaped => {
                self.filter.update(cx, |it, cx| it.set_text("", cx));
                window.focus(&self.focus, cx);
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    /// What is listed now.
    pub(crate) fn lines(&self, cx: &App) -> Vec<Line> {
        let filter = self.filter.read(cx).text().to_owned();
        let note = |text: String, warning| Line::Note { text, warning };
        let mut lines = Vec::new();
        if let Some(root) = &self.root {
            let name = root
                .file_name()
                .map_or_else(|| "Repository".into(), |it| it.to_string_lossy().into_owned());
            lines.push(Line::Heading(name));
            match &self.read {
                None | Some(repo::Read::Missing) => lines.push(note(
                    format!("No {RELATIVE_PATH} here. A snippet saved to this repository goes there, asked first."),
                    false,
                )),
                Some(repo::Read::Broken(problem)) => lines.push(note(
                    format!("{RELATIVE_PATH} doesn't read as JSON — {}", problem.text()),
                    true,
                )),
                Some(repo::Read::Refused(why)) => lines.push(note(why.clone(), true)),
                Some(repo::Read::Contents(contents)) => {
                    let kept = theirs_matching(&contents.snippets, &filter);
                    if contents.snippets.is_empty() {
                        lines.push(note(format!("{RELATIVE_PATH} lists no snippets."), false));
                    } else if kept.is_empty() {
                        lines.push(note(format!("No snippet here matches “{filter}”."), false));
                    }
                    for (group, members) in grouped(&kept, |it| it.group.clone()) {
                        lines.extend(group.map(Line::Group));
                        lines.extend(members.into_iter().map(Line::Theirs));
                    }
                    lines.extend(contents.skipped.iter().map(|it| note(it.clone(), false)));
                }
            }
            lines.push(Line::Heading("My Snippets".into()));
        }
        let kept = self.kept.read(cx);
        if kept.snippets().is_empty() {
            lines.push(note("No snippets yet. A command you keep running, saved by name. {{value}} in one is asked for when you use it.".into(), false));
        } else {
            let shown = mine_shown(kept, &filter);
            if shown.is_empty() {
                lines.push(note(format!("No snippet matches “{filter}”."), false));
            }
            lines.extend(shown.into_iter().map(Line::Mine));
        }
        lines
    }

    fn lead_at(&self, lines: &[Line]) -> Option<usize> {
        let lead = self.lead.as_ref()?;
        lines.iter().position(|it| it.key().as_ref() == Some(lead))
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let lines = self.lines(cx);
        let rows: Vec<usize> = (0..lines.len()).filter(|at| lines[*at].key().is_some()).collect();
        if rows.is_empty() {
            return;
        }
        let now = self.lead_at(&lines).and_then(|at| rows.iter().position(|it| *it == at));
        let to = match now {
            None => 0,
            Some(at) => at.saturating_add_signed(by).min(rows.len() - 1),
        };
        self.lead = lines[rows[to]].key();
        cx.notify();
    }

    /// ⌥↑ ⌥↓: one of yours moved by one, as a drag onto its neighbour does.
    fn shift(&mut self, by: isize, cx: &mut Context<Self>) {
        let lines = self.lines(cx);
        let mine: Vec<String> = lines
            .iter()
            .filter_map(|it| match it {
                Line::Mine(it) => Some(it.id.clone()),
                _ => None,
            })
            .collect();
        let Some(lead) = self.lead.clone() else { return };
        let Some(at) = mine.iter().position(|it| *it == lead) else { return };
        let Some(target) = at.checked_add_signed(by).and_then(|it| mine.get(it)).cloned() else {
            return;
        };
        self.kept.update(cx, |it, cx| it.move_onto(&lead, &target, cx));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.alt && !held.control && !held.platform {
            match event.keystroke.key.as_str() {
                "up" => self.shift(-1, cx),
                "down" => self.shift(1, cx),
                _ => return,
            }
            return cx.stop_propagation();
        }
        if held.control || held.alt || held.platform || held.function {
            return;
        }
        let lines = self.lines(cx);
        let at = self.lead_at(&lines);
        match event.keystroke.key.as_str() {
            "up" => self.walk(-1, cx),
            "down" => self.walk(1, cx),
            "enter" => match at {
                Some(at) => self.run(&lines[at], window, cx),
                None => return,
            },
            "m" => match at {
                Some(at) => self.menu(&lines[at], gpui::point(px(40.0), px(120.0)), window, cx),
                None => return,
            },
            "/" => window.focus(&self.filter.focus_handle(cx), cx),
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

    pub(crate) fn run(&mut self, line: &Line, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = line.command().map(str::to_owned) else { return };
        self.lead = line.key();
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| crate::run(&workspace, &command, window, cx));
        cx.notify();
    }

    fn new_snippet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, kept) = (self.workspace.clone(), self.kept.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| crate::edit(&kept, None, it, window, cx));
        });
    }

    fn menu(
        &mut self,
        line: &Line,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(command) = line.command().map(str::to_owned) else { return };
        self.lead = line.key();
        let (workspace, kept) = (self.workspace.clone(), self.kept.clone());
        let mut entries: Vec<Entry> = Vec::new();
        let runs = (workspace.clone(), command.clone());
        entries.push(
            MenuItem::new("Run", move |window, cx| crate::run(&runs.0, &runs.1, window, cx)).into(),
        );
        if let Line::Mine(snippet) = line {
            let on = |label: &str,
                      does: fn(
                &Entity<Kept>,
                &Snippet,
                &mut Workspace,
                &mut Window,
                &mut Context<Workspace>,
            )| {
                let (workspace, kept, snippet) = (workspace.clone(), kept.clone(), snippet.clone());
                MenuItem::new(label.to_owned(), move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| does(&kept, &snippet, it, window, cx));
                })
            };
            entries.push(
                on("Edit…", |kept, it, ws, window, cx| {
                    crate::edit(kept, Some(it.clone()), ws, window, cx)
                })
                .into(),
            );
            if let Some(root) = self.root.clone() {
                let (workspace, snippet) = (workspace.clone(), snippet.clone());
                let save = MenuItem::new("Save to This Repository…", move |window, cx| {
                    let root = root.clone();
                    let _ = workspace.update(cx, |it, cx| {
                        crate::save_to_repository(&snippet, root, it, window, cx)
                    });
                });
                entries.push(save.into());
            }
            entries.push(Entry::Line);
            entries.push(on("Delete…", crate::delete).into());
        }
        entries.push(Entry::Line);
        let copies = workspace.clone();
        let copy = MenuItem::new("Copy Command", move |_, cx| {
            let _ = copies.update(cx, |it, cx| it.copy(command.clone(), cx));
        });
        entries.push(copy.into());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
        cx.notify();
    }

    /// As a scenario reads it.
    pub(crate) fn nodes(&self, cx: &App) -> Vec<Node> {
        let lines = self.lines(cx);
        let lead = self.lead_at(&lines);
        let node = |(at, line): (usize, &Line)| match line {
            Line::Heading(text) => Node::new("heading").id("snippets.heading").text(text),
            Line::Group(text) => Node::new("heading").id("snippets.group").text(text),
            Line::Note { text, warning } => {
                let node = Node::new("note").id("snippets.note").text(text);
                if *warning { node.state("warning") } else { node }
            }
            Line::Theirs(_) | Line::Mine(_) => {
                let key = line.key().unwrap_or_default();
                let name = match line {
                    Line::Theirs(it) => &it.name,
                    Line::Mine(it) => &it.name,
                    _ => unreachable!("a row"),
                };
                let words = format!("{name} · {}", line.command().unwrap_or_default());
                let row = Node::new("row").id(&format!("snippets.row.{key}")).text(&words);
                if Some(at) == lead { row.state("selected") } else { row }
            }
        };
        lines.iter().enumerate().map(node).collect()
    }

    fn line(&self, at: usize, line: &Line, is_lead: bool, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        match line {
            Line::Heading(text) => div()
                .px(px(12.0))
                .pt(px(8.0))
                .pb(px(2.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text2)
                .child(text.to_uppercase())
                .into_any_element(),
            Line::Group(text) => div()
                .px(px(12.0))
                .pt(px(4.0))
                .text_size(px(10.0))
                .text_color(theme.text3)
                .child(text.clone())
                .into_any_element(),
            Line::Note { text, warning } => div()
                .px(px(12.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .text_color(if *warning { theme.orange_text } else { theme.text3 })
                .child(text.clone())
                .into_any_element(),
            Line::Theirs(_) | Line::Mine(_) => {
                let (name, detail) = match line {
                    Line::Theirs(it) => (
                        it.name.clone(),
                        it.description.clone().unwrap_or_else(|| it.command.clone()),
                    ),
                    Line::Mine(it) => (it.name.clone(), it.command.clone()),
                    _ => unreachable!("a row"),
                };
                let (clicked, pressed) = (line.clone(), line.clone());
                let mine = match line {
                    Line::Mine(it) => Some(it.clone()),
                    _ => None,
                };
                let row = div()
                    .id(("snippet", at))
                    .role(Role::ListItem)
                    .aria_label(format!("{name}, {detail}"))
                    .aria_selected(is_lead)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .h(ROW)
                    .px(px(12.0))
                    .when(is_lead, |it| it.bg(theme.row_selected))
                    .child(div().truncate().text_color(theme.text).child(name))
                    .child(
                        div()
                            .truncate()
                            .font_family("monospace")
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(detail),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.run(&clicked, window, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.menu(&pressed, event.position, window, cx);
                        }),
                    );
                // Yours are put in order by dragging one onto another.
                let Some(mine) = mine else { return row.into_any_element() };
                let dragged = Dragged { id: mine.id.clone(), name: mine.name.clone(), theme };
                let target = mine.id;
                let accent = theme.accent;
                row.on_drag(dragged, |it, _, _, cx| cx.new(|_| it.clone()))
                    .drag_over::<Dragged>(move |style, _, _, _| {
                        style.border_t_2().border_color(accent)
                    })
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                        this.kept.update(cx, |it, cx| it.move_onto(&dragged.id, &target, cx));
                    }))
                    .into_any_element()
            }
        }
    }
}

/// The repository's that each word of `filter` is in, name, command or description.
fn theirs_matching(snippets: &[RepoSnippet], filter: &str) -> Vec<RepoSnippet> {
    let as_mine: Vec<Snippet> = snippets
        .iter()
        .enumerate()
        .map(|(at, it)| {
            let words = format!("{} {}", it.command, it.description.clone().unwrap_or_default());
            Snippet::new(at.to_string(), it.name.clone(), words)
        })
        .collect();
    let kept = matching(&as_mine, filter);
    kept.iter().filter_map(|it| snippets.get(it.id.parse::<usize>().ok()?).cloned()).collect()
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let add = button("new snippet", Icon::PLUS, px(20.0), "New Snippet", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.new_snippet(window, cx)));
        let header =
            panel_header("Snippets", "Commands you keep running, and the repository's", &theme)
                .child(add);
        let filter = div().flex_none().px(px(8.0)).pb(px(6.0)).child(filter_box(
            &self.filter,
            Icon::SEARCH,
            &theme,
        ));
        let lines = self.lines(cx);
        let lead = self.lead_at(&lines);
        let cx: &Context<Self> = cx;
        let rows: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .map(|(at, it)| self.line(at, it, Some(at) == lead, cx))
            .collect();
        let list = div()
            .id("the snippets")
            .role(Role::List)
            .aria_label("Snippets")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows);
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header)
            .child(filter)
            .child(list)
    }
}
