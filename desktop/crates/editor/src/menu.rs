//! What a right click offers. The caret goes there first, unless what is
//! selected was clicked, so a command is about what is under the pointer. It
//! has the keyboard while it is there, as a menu has, and gives it back to the
//! text before it does what was chosen.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Action, Anchor, AnyElement, App, Bounds, Context, Div, FocusHandle, Focusable as _,
    KeyDownEvent, MouseDownEvent, Pixels, Point, Role, SharedString, Subscription, Task, Window,
    anchored, canvas, deferred, div, point, prelude::*, px,
};
use gpui_base::input as view;
use overterm_field::edit;
use overterm_syntax::Language;

use crate::keys::{self, Command};
use crate::pane::EditorPane;
use crate::picker::raised;

const ROW: f32 = 24.;
const WIDTH: f32 = 230.;
/// What a list beside another may need.
const MOST_WIDTH: f32 = 280.;
/// Between a list's edge and its first row.
const INSET: f32 = 4.;
/// Between it and the window's edge.
const EDGE: f32 = 4.;
/// The pointer has so long to go over other rows to the list beside its own.
const STAYS: Duration = Duration::from_millis(300);

type Can = fn(&EditorPane, &App) -> bool;
/// A command by its name, and when it can be done.
type Does = (&'static str, Can);

enum Item {
    Does(&'static str, Can),
    /// "Open in" the program that files were opened in last, if there was one.
    OpensIn(&'static str),
    /// A list of its own beside this one.
    Opens(&'static str, &'static [Does]),
}

const TEXTS: &[Item] = &[
    Item::Does("edit.cut", |pane, cx| pane.can_edit() && pane.has_selection(cx)),
    Item::Does("edit.copy", EditorPane::has_selection),
    Item::Does("edit.paste", |pane, _| pane.can_edit()),
    Item::Does("edit.selectAll", |_, _| true),
];
const FOLDING: &[Does] = &[
    ("editor.fold", |_, _| true),
    ("editor.unfold", EditorPane::is_at_fold),
    ("editor.foldAll", |_, _| true),
    ("editor.unfoldAll", EditorPane::has_folds),
    ("editor.foldLevel1", |_, _| true),
    ("editor.foldLevel2", |_, _| true),
    ("editor.foldLevel3", |_, _| true),
];
const ALL: &[&[Item]] = &[
    &[
        Item::Does("editor.goToDefinition", |pane, _| pane.has_server()),
        Item::Does("editor.findReferences", |pane, _| pane.has_server()),
        Item::Does("editor.goToSymbol", |pane, _| {
            pane.has_server() || pane.language().is_some_and(Language::has_symbols)
        }),
    ],
    &[
        Item::Does("editor.renameSymbol", |pane, _| pane.can_edit() && pane.has_server()),
        Item::Does("editor.format", |pane, cx| {
            pane.can_edit() && (pane.has_server() || pane.is_helped(cx))
        }),
        Item::Does("editor.toggleComment", |pane, _| {
            pane.can_edit() && pane.language().is_some_and(|language| language.comment.is_some())
        }),
        Item::Opens("Folding", FOLDING),
    ],
    &[
        Item::Does("editor.showOldLines", EditorPane::is_at_change),
        Item::Does("editor.revertHunk", |pane, cx| pane.can_edit() && pane.is_at_change(cx)),
        Item::Does("editor.showCommit", EditorPane::has_commit),
        Item::Does("editor.fixProblems", |pane, _| pane.problem_count().is_some()),
    ],
    &[
        Item::Does("file.saveAs", |pane, _| pane.can_go_elsewhere()),
        Item::OpensIn("editor.openElsewhere"),
        Item::Does("editor.openWith", |pane, _| pane.is_of_a_file()),
        Item::Does("editor.run", |pane, _| pane.is_of_a_file()),
    ],
    &[
        Item::Does("editor.copyNoteLink", |pane, _| pane.is_named_in_notes()),
        Item::Does("editor.notesMentioning", |pane, _| pane.is_named_in_notes()),
    ],
    TEXTS,
];

enum Then {
    Do(&'static Command),
    Open(&'static [Does]),
}

struct Row {
    title: SharedString,
    then: Then,
    key: SharedString,
    can: bool,
    /// There is a line over it.
    is_first: bool,
}

#[derive(Default)]
pub(crate) struct List {
    rows: Vec<Row>,
    chosen: Option<usize>,
}

/// The list a row opened. It has the keyboard while something in it is chosen.
struct Beside {
    of: usize,
    list: List,
    closing: Option<Task<()>>,
}

pub(crate) struct Menu {
    at: Point<Pixels>,
    pub list: List,
    beside: Option<Beside>,
    /// Where the row that opens a list was drawn, and that list.
    opener: Rc<Cell<Option<Bounds<Pixels>>>>,
    drawn_beside: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
    _left: Subscription,
}

impl List {
    /// To the next one that can be done, and around.
    pub fn go(&mut self, by: isize) {
        let count = self.rows.len() as isize;
        let from = match self.chosen {
            Some(at) => at as isize,
            None if by > 0 => -1,
            None => count,
        };
        let mut all = (1..=count).map(|step| (from + by * step).rem_euclid(count) as usize);
        self.chosen = all.find(|at| self.rows[*at].can);
    }

    /// To the first, or to the last.
    fn go_to_end(&mut self, by: isize) {
        self.chosen = None;
        self.go(by);
    }

    /// To the next one that begins with `letter`.
    fn go_to(&mut self, letter: char) {
        let after = self.chosen.map_or(0, |at| at + 1);
        let begins = |at: &usize| {
            let row = &self.rows[*at];
            let first = row.title.chars().next();
            row.can && first.is_some_and(|first| first.eq_ignore_ascii_case(&letter))
        };
        let next = (after..self.rows.len()).chain(0..after).find(begins);
        self.chosen = next.or(self.chosen);
    }

    fn chosen(&self) -> Option<&Row> {
        self.rows.get(self.chosen?).filter(|row| row.can)
    }
}

impl Menu {
    /// The list the keyboard is in.
    fn active(&mut self) -> &mut List {
        match &mut self.beside {
            Some(beside) if beside.list.chosen.is_some() => &mut beside.list,
            _ => &mut self.list,
        }
    }

    fn is_beside(&self) -> bool {
        self.beside.as_ref().is_some_and(|beside| beside.list.chosen.is_some())
    }

    fn close_beside(&mut self) {
        if let Some(beside) = self.beside.take() {
            self.list.chosen = Some(beside.of);
        }
    }

    /// Another row was chosen with a key.
    fn moved(&mut self) {
        if self.beside.as_ref().is_some_and(|beside| self.list.chosen != Some(beside.of)) {
            self.beside = None;
        }
    }
}

impl EditorPane {
    fn has_selection(&self, cx: &App) -> bool {
        self.standing(cx).iter().any(|(one, _)| !one.is_empty())
    }

    /// What the app's Edit menu can have of it now, done as its keys do it. With
    /// the keyboard in a field over the text it is that one's.
    pub(crate) fn edited(&self, around: Div, window: &Window, cx: &App) -> Div {
        let in_text = self.view.focus_handle(cx).is_focused(window);
        let buffer = self.document.buffer();
        let (edits, selects) = (self.can_edit(), self.has_selection(cx));
        let known: [(bool, Box<dyn Action>); 6] = [
            (edits && buffer.can_undo(), Box::new(view::Undo)),
            (edits && buffer.can_redo(), Box::new(view::Redo)),
            (edits && selects, Box::new(view::Cut)),
            (selects, Box::new(view::Copy)),
            (edits, Box::new(view::Paste)),
            (true, Box::new(view::SelectAll)),
        ];
        edit::known_as(around, known.map(|(can, name)| (can || !in_text).then_some(name)))
    }

    pub(crate) fn has_server(&self) -> bool {
        self.service.server.is_some()
    }

    /// The keyboard's: at the caret, or where the text begins if that isn't seen.
    pub(crate) fn show_menu(
        &mut self,
        _: &keys::ShowMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.view.read(cx).cursor();
        let line = self.line_at(caret, cx).map(|line| line.bottom_left());
        let Some(at) = line.or_else(|| Some(self.view.read(cx).text_bounds()?.origin)) else {
            return;
        };
        self.open_menu(at, window, cx);
        if let Some(menu) = &mut self.menu {
            menu.list.go(1);
        }
    }

    pub(crate) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = if self.is_line() { &ALL[ALL.len() - 1..] } else { ALL };
        let mut list = List::default();
        for (group, all) in groups.iter().enumerate() {
            for (index, item) in all.iter().enumerate() {
                let row = match item {
                    Item::Does(id, can) => self.command_row(id, *can, window, cx),
                    Item::OpensIn(id) => {
                        let name = self.options.opener.name(cx).filter(|_| self.is_of_a_file());
                        name.and_then(|name| {
                            let row = self.command_row(id, |_, _| true, window, cx)?;
                            Some(Row { title: format!("Open in {name}").into(), ..row })
                        })
                    }
                    Item::Opens(title, all) => {
                        let (then, key) = (Then::Open(all), SharedString::default());
                        let title = SharedString::from(*title);
                        Some(Row { title, then, key, can: true, is_first: false })
                    }
                };
                let is_first = group > 0 && index == 0;
                list.rows.extend(row.map(|row| Row { is_first, ..row }));
            }
        }
        let focus = cx.focus_handle();
        let left = cx.on_focus_out(&focus, window, |pane, _, window, cx| {
            pane.close_menu(window, cx);
        });
        // What is selected is still seen as the text's.
        self.view.update(cx, |view, cx| view.set_selection_focus(Some(focus.clone()), cx));
        window.focus(&focus, cx);
        self.menu = Some(Menu {
            at,
            list,
            beside: None,
            opener: Rc::default(),
            drawn_beside: Rc::default(),
            focus,
            _left: left,
        });
        cx.notify();
    }

    fn command_row(&self, id: &str, can: Can, window: &Window, cx: &App) -> Option<Row> {
        let command = Command::named(id)?;
        let text = self.view.focus_handle(cx);
        let bound = window.bindings_for_action_in(&*command.action(), &text);
        let key = command.main_of(&bound, cx).map(|one| keys::shown(one.keystrokes()));
        Some(Row {
            title: command.title.into(),
            then: Then::Do(command),
            key: key.unwrap_or_default().into(),
            can: can(self, cx),
            is_first: false,
        })
    }

    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        // Unless it went elsewhere already.
        if menu.focus.is_focused(window) {
            window.focus(&self.view.focus_handle(cx), cx);
        }
        self.view.update(cx, |view, cx| view.set_selection_focus(None, cx));
        cx.notify();
    }

    /// Opens the list of the row `of`, if it has one; `goes`: the keyboard
    /// goes there.
    fn open_beside(&mut self, of: usize, goes: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let Some(Row { then: Then::Open(all), .. }) = menu.list.rows.get(of) else { return };
        let is_there = menu.beside.is_some();
        let rows = all.iter().filter_map(|(id, can)| self.command_row(id, *can, window, cx));
        let list = List { rows: rows.collect(), chosen: None };
        let Some(menu) = &mut self.menu else { return };
        menu.list.chosen = Some(of);
        if !is_there {
            menu.beside = Some(Beside { of, list, closing: None });
        }
        if let Some(beside) = &mut menu.beside {
            beside.closing = None;
            if goes {
                beside.list.go_to_end(1);
            }
        }
        cx.notify();
    }

    fn do_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        let (of, Some(row)) = (menu.list.chosen, menu.active().chosen()) else { return };
        let action = match row.then {
            Then::Do(command) => command.action(),
            Then::Open(_) => {
                let of = of.expect("it is chosen");
                return self.open_beside(of, true, window, cx);
            }
        };
        self.close_menu(window, cx);
        window.dispatch_action(action, cx);
    }

    fn menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        let pressed = &event.keystroke;
        if pressed.modifiers.control || pressed.modifiers.alt || pressed.modifiers.platform {
            return;
        }
        match pressed.key.as_str() {
            "up" => menu.active().go(-1),
            "down" => menu.active().go(1),
            "home" | "pageup" => menu.active().go_to_end(1),
            "end" | "pagedown" => menu.active().go_to_end(-1),
            "left" => menu.close_beside(),
            "right" => {
                let of = menu.list.chosen.filter(|_| !menu.is_beside());
                if let Some(of) = of {
                    self.open_beside(of, true, window, cx);
                }
            }
            "enter" | "space" => self.do_chosen(window, cx),
            "escape" if menu.is_beside() => menu.close_beside(),
            "escape" => self.close_menu(window, cx),
            key => {
                let mut letters = key.chars();
                if let (Some(letter), None) = (letters.next(), letters.next()) {
                    menu.active().go_to(letter);
                }
            }
        }
        if let Some(menu) = &mut self.menu {
            menu.moved();
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The pointer came over a row, or left it.
    fn menu_hover(
        &mut self,
        (index, is_beside): (usize, bool),
        is_over: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.menu else { return };
        cx.notify();
        if is_beside {
            let Some(beside) = &mut menu.beside else { return };
            let list = &mut beside.list;
            if is_over {
                list.chosen = Some(index).filter(|at| list.rows[*at].can);
                (beside.closing, menu.list.chosen) = (None, Some(beside.of));
            } else if list.chosen == Some(index) {
                list.chosen = None;
            }
            return;
        }
        let opened = menu.beside.as_ref().map(|beside| beside.of);
        if !is_over {
            if menu.list.chosen == Some(index) && opened != Some(index) {
                menu.list.chosen = None;
            }
            return;
        }
        let row = &menu.list.rows[index];
        let opens = matches!(row.then, Then::Open(_));
        menu.list.chosen = row.can.then_some(index);
        if opens {
            self.open_beside(index, false, window, cx);
        } else if let Some(beside) = &mut menu.beside {
            beside.list.chosen = None;
            beside.closing = Some(cx.spawn(async move |pane, cx| {
                cx.background_executor().timer(STAYS).await;
                let _ = pane.update(cx, |pane, cx| {
                    if let Some(menu) = &mut pane.menu {
                        menu.beside = None;
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(crate) fn menu_box(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let drawn = menu.drawn_beside.clone();
        let list = self.menu_list(&menu.list, false, window, cx);
        // What was pressed there is done all the same.
        let list =
            list.on_mouse_down_out(cx.listener(move |pane, event: &MouseDownEvent, window, cx| {
                if !drawn.get().is_some_and(|beside| beside.contains(&event.position)) {
                    pane.close_menu(window, cx);
                }
            }));
        let menus = div()
            .id("menu")
            .role(Role::Menu)
            .aria_label("Text")
            .track_focus(&menu.focus)
            .key_context("OvertermMenu")
            .on_key_down(cx.listener(Self::menu_key))
            .child(list)
            .children(self.beside_box(menu, window, cx));
        let place = anchored().position(menu.at + point(px(1.), px(1.)));
        let place = place.snap_to_window_with_margin(px(EDGE)).child(menus);
        Some(deferred(place).with_priority(2).into_any_element())
    }

    /// The list beside the one that opened it, on the side that has the room.
    fn beside_box(
        &self,
        menu: &Menu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        menu.drawn_beside.set(None);
        let beside = menu.beside.as_ref()?;
        let row = menu.opener.get()?;
        let fits = row.right() + px(MOST_WIDTH + EDGE) <= window.viewport_size().width;
        let (corner, side) =
            if fits { (Anchor::TopLeft, row.right()) } else { (Anchor::TopRight, row.left()) };
        let drawn = menu.drawn_beside.clone();
        let list = self
            .menu_list(&beside.list, true, window, cx)
            .role(Role::Menu)
            .aria_label(menu.list.rows[beside.of].title.clone())
            .child(whole_place(move |bounds| drawn.set(Some(bounds))));
        // Its first row beside the one that opened it, which has the border
        // over it too.
        let at = point(side, row.top() - px(INSET + 1.));
        let place = anchored().anchor(corner).position(at);
        Some(place.snap_to_window_with_margin(px(EDGE)).child(list).into_any_element())
    }

    fn menu_list(
        &self,
        list: &List,
        is_beside: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rows = list.rows.iter().enumerate();
        let rows = rows.map(|(index, row)| {
            self.menu_row(row, (index, is_beside), list.chosen == Some(index), cx)
        });
        let rows: Vec<_> = rows.collect();
        raised(&self.look)
            .id(if is_beside { "beside" } else { "rows" })
            .flex()
            .flex_col()
            .min_w(px(WIDTH))
            .max_h(window.viewport_size().height - px(EDGE * 2.))
            .overflow_y_scroll()
            .py(px(INSET))
            .text_color(self.look.text)
            .children(rows)
    }

    fn menu_row(
        &self,
        row: &Row,
        (index, is_beside): (usize, bool),
        is_chosen: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (menu, look) = (self.menu.as_ref(), &self.look);
        let title = row.title.clone();
        let label = if row.can { title.clone() } else { format!("{title}, unavailable").into() };
        let line = div().flex_none().h(px(1.)).my(px(4.)).bg(look.border);
        let opens = matches!(row.then, Then::Open(_));
        let opener = menu.filter(|_| opens).map(|menu| {
            let (place, is_open) = (menu.opener.clone(), menu.beside.is_some());
            (whole_place(move |bounds| place.set(Some(bounds))), is_open)
        });
        let shown = div()
            .id(index)
            .role(Role::MenuItem)
            .aria_label(label)
            .when(!row.key.is_empty(), |one| one.aria_keyshortcuts(row.key.clone()))
            .when(is_chosen, |one| one.aria_active_descendant().bg(look.selection))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .h(px(ROW))
            .px(px(12.))
            .when(!row.can, |one| one.text_color(look.dim.opacity(0.6)))
            .on_hover(cx.listener(move |pane, is_over: &bool, window, cx| {
                pane.menu_hover((index, is_beside), *is_over, window, cx);
            }))
            .on_click(cx.listener(move |pane, _, window, cx| {
                let Some(menu) = &mut pane.menu else { return };
                let beside = menu.beside.as_mut().map(|beside| &mut beside.list);
                match beside.filter(|_| is_beside) {
                    Some(list) => list.chosen = Some(index),
                    None if opens => return pane.open_beside(index, false, window, cx),
                    None => {
                        menu.list.chosen = Some(index);
                        menu.moved();
                    }
                }
                pane.do_chosen(window, cx);
            }))
            .child(title)
            .child(div().when(row.can, |key| key.text_color(look.dim)).child(if opens {
                "›".into()
            } else {
                row.key.clone()
            }))
            .map(|one| match opener {
                Some((place, is_open)) => one.aria_expanded(is_open).child(place),
                None => one,
            });
        let whole = div().flex().flex_col().flex_none();
        whole.when(row.is_first, |all| all.child(line)).child(shown).into_any_element()
    }

    /// Each as "title|key", in brackets what can't be done, the chosen one
    /// with a sign before it; the list beside after a line.
    #[cfg(test)]
    pub(crate) fn menu_rows(&self) -> Option<Vec<String>> {
        let menu = self.menu.as_ref()?;
        let rows = |list: &List| -> Vec<String> {
            let row = |(index, row): (usize, &Row)| {
                let sign = if list.chosen == Some(index) { ">" } else { "" };
                let key = if matches!(row.then, Then::Open(_)) { "›" } else { &*row.key };
                let whole = format!("{sign}{}|{key}", row.title);
                if row.can { whole } else { format!("({whole})") }
            };
            list.rows.iter().enumerate().map(row).collect()
        };
        let mut all = rows(&menu.list);
        if let Some(beside) = &menu.beside {
            all.push("-".to_owned());
            all.extend(rows(&beside.list));
        }
        Some(all)
    }

    #[cfg(test)]
    pub(crate) fn menu_places(&self) -> [Option<Bounds<Pixels>>; 2] {
        self.menu.as_ref().map_or([None; 2], |menu| [menu.opener.get(), menu.drawn_beside.get()])
    }
}

/// Says where what it is in was drawn.
fn whole_place(says: impl FnOnce(Bounds<Pixels>) + 'static) -> impl IntoElement {
    canvas(move |bounds, _, _| says(bounds), |_, (), _, _| ()).absolute().inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_command() {
        for item in ALL.iter().copied().flatten() {
            let ids = match item {
                Item::Does(id, _) | Item::OpensIn(id) => vec![*id],
                Item::Opens(_, all) => all.iter().map(|(id, _)| *id).collect(),
            };
            for id in ids {
                assert!(Command::named(id).is_some(), "{id}");
            }
        }
    }
}
