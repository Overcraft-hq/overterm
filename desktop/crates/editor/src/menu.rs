//! What a right click offers. The caret goes there first, unless what is
//! selected was clicked, so a command is about what is under the pointer. It
//! has the keyboard while it is there, as a menu has, and gives it back to the
//! text before it does what was chosen.

use gpui::{
    Action, AnyElement, App, Context, Div, FocusHandle, Focusable as _, KeyDownEvent, Pixels,
    Point, Role, SharedString, Subscription, Window, anchored, deferred, div, point, prelude::*,
    px,
};
use gpui_base::input as view;
use overterm_field::edit;
use overterm_syntax::Language;

use crate::keys::{self, Command};
use crate::pane::EditorPane;
use crate::picker::raised;

const ROW: f32 = 24.;
/// Between it and the window's edge.
const EDGE: f32 = 4.;

type Can = fn(&EditorPane, &App) -> bool;

/// The commands by their names, and when each can be done.
const TEXTS: &[(&str, Can)] = &[
    ("editor.cut", |pane, cx| pane.can_edit() && pane.has_selection(cx)),
    ("editor.copy", EditorPane::has_selection),
    ("editor.paste", |pane, _| pane.can_edit()),
    ("editor.selectEverything", |_, _| true),
];
const ALL: &[&[(&str, Can)]] = &[
    &[
        ("editor.goToDefinition", |pane, _| pane.has_server()),
        ("editor.findReferences", |pane, _| pane.has_server()),
        ("editor.goToSymbol", |pane, _| {
            pane.has_server() || pane.language().is_some_and(Language::has_symbols)
        }),
    ],
    &[
        ("editor.renameSymbol", |pane, _| pane.can_edit() && pane.has_server()),
        ("editor.formatDocument", |pane, _| pane.can_edit() && pane.has_server()),
        ("editor.toggleComment", |pane, _| {
            pane.can_edit() && pane.language().is_some_and(|language| language.comment.is_some())
        }),
    ],
    TEXTS,
];

struct Row {
    command: &'static Command,
    key: SharedString,
    can: bool,
    /// There is a line over it.
    is_first: bool,
}

pub(crate) struct Menu {
    at: Point<Pixels>,
    rows: Vec<Row>,
    chosen: Option<usize>,
    focus: FocusHandle,
    _left: Subscription,
}

impl Menu {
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

    /// To the next one that begins with `letter`.
    fn go_to(&mut self, letter: char) {
        let after = self.chosen.map_or(0, |at| at + 1);
        let begins = |at: &usize| {
            let row = &self.rows[*at];
            let first = row.command.title.chars().next();
            row.can && first.is_some_and(|first| first.eq_ignore_ascii_case(&letter))
        };
        let next = (after..self.rows.len()).chain(0..after).find(begins);
        self.chosen = next.or(self.chosen);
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

    fn has_server(&self) -> bool {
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
            menu.go(1);
        }
    }

    pub(crate) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.view.focus_handle(cx);
        let groups = if self.is_line() { &ALL[ALL.len() - 1..] } else { ALL };
        let mut rows = Vec::new();
        for (group, all) in groups.iter().enumerate() {
            for (index, (id, can)) in all.iter().enumerate() {
                let Some(command) = Command::named(id) else { continue };
                let bound = window.bindings_for_action_in(&*command.action(), &text);
                let key = command.main_of(&bound).map(|one| keys::shown(one.keystrokes()));
                let can = can(self, cx);
                let is_first = group > 0 && index == 0;
                rows.push(Row { command, key: key.unwrap_or_default().into(), can, is_first });
            }
        }
        let focus = cx.focus_handle();
        let left = cx.on_focus_out(&focus, window, |pane, _, window, cx| {
            pane.close_menu(window, cx);
        });
        // What is selected is still seen as the text's.
        self.view.update(cx, |view, cx| view.set_selection_focus(Some(focus.clone()), cx));
        window.focus(&focus, cx);
        self.menu = Some(Menu { at, rows, chosen: None, focus, _left: left });
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        // Unless it went elsewhere already.
        if menu.focus.is_focused(window) {
            window.focus(&self.view.focus_handle(cx), cx);
        }
        self.view.update(cx, |view, cx| view.set_selection_focus(None, cx));
        cx.notify();
    }

    fn do_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let chosen = menu.chosen.and_then(|at| menu.rows.get(at));
        let Some(row) = chosen.filter(|row| row.can) else { return };
        let action = row.command.action();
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
            "up" => menu.go(-1),
            "down" => menu.go(1),
            "home" | "pageup" => {
                menu.chosen = None;
                menu.go(1);
            }
            "end" | "pagedown" => {
                menu.chosen = None;
                menu.go(-1);
            }
            "enter" | "space" => self.do_chosen(window, cx),
            "escape" => self.close_menu(window, cx),
            key => {
                let mut letters = key.chars();
                if let (Some(letter), None) = (letters.next(), letters.next()) {
                    menu.go_to(letter);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn menu_box(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let rows = (0..menu.rows.len()).filter_map(|index| self.menu_row(index, cx));
        let rows: Vec<_> = rows.collect();
        let list = raised(&self.look)
            .id("menu")
            .role(Role::Menu)
            .aria_label("Text")
            .track_focus(&menu.focus)
            .key_context("OvertermMenu")
            .on_key_down(cx.listener(Self::menu_key))
            // What was pressed there is done all the same.
            .on_mouse_down_out(cx.listener(|pane, _, window, cx| pane.close_menu(window, cx)))
            .flex()
            .flex_col()
            .min_w(px(230.))
            .max_h(window.viewport_size().height - px(EDGE * 2.))
            .overflow_y_scroll()
            .py(px(4.))
            .text_color(self.look.text)
            .children(rows);
        let place = anchored().position(menu.at + point(px(1.), px(1.)));
        let place = place.snap_to_window_with_margin(px(EDGE)).child(list);
        Some(deferred(place).with_priority(2).into_any_element())
    }

    fn menu_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (menu, look) = (self.menu.as_ref()?, &self.look);
        let row = menu.rows.get(index)?;
        let is_chosen = menu.chosen == Some(index);
        let title = row.command.title;
        let label = if row.can { title.into() } else { format!("{title}, unavailable") };
        let line = div().flex_none().h(px(1.)).my(px(4.)).bg(look.border);
        let shown = div()
            .id(index)
            .role(Role::MenuItem)
            .aria_label(SharedString::from(label))
            .when(!row.key.is_empty(), |one| one.aria_keyshortcuts(row.key.clone()))
            .when(is_chosen, |one| one.aria_active_descendant().bg(look.selection))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .h(px(ROW))
            .px(px(12.))
            .when(!row.can, |one| one.text_color(look.dim.opacity(0.6)))
            .on_hover(cx.listener(move |pane, is_over: &bool, _, cx| {
                let Some(menu) = &mut pane.menu else { return };
                if *is_over {
                    menu.chosen = Some(index).filter(|at| menu.rows[*at].can);
                } else if menu.chosen == Some(index) {
                    menu.chosen = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |pane, _, window, cx| {
                if let Some(menu) = &mut pane.menu {
                    menu.chosen = Some(index);
                }
                pane.do_chosen(window, cx);
            }))
            .child(title)
            .child(div().when(row.can, |key| key.text_color(look.dim)).child(row.key.clone()));
        let whole = div().flex().flex_col().flex_none();
        Some(whole.when(row.is_first, |all| all.child(line)).child(shown).into_any_element())
    }

    /// Each as "title|key", in brackets what can't be done, the chosen one
    /// with a sign before it.
    #[cfg(test)]
    pub(crate) fn menu_rows(&self) -> Option<Vec<String>> {
        let menu = self.menu.as_ref()?;
        let row = |(index, row): (usize, &Row)| {
            let sign = if menu.chosen == Some(index) { ">" } else { "" };
            let whole = format!("{sign}{}|{}", row.command.title, row.key);
            if row.can { whole } else { format!("({whole})") }
        };
        Some(menu.rows.iter().enumerate().map(row).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_command() {
        for (id, _) in ALL.iter().copied().flatten() {
            assert!(Command::named(id).is_some(), "{id}");
        }
    }
}
