//! Replacing what was found: one match and on to the next, or all of them as
//! one step to take back. All are looked for beside the interface, in the text
//! as it is then; when it was edited meanwhile, nothing is replaced.

use gpui::{
    AnyElement, AppContext as _, Context, Div, Entity, Focusable as _, Role, SharedString, Task,
    Window, div, prelude::*, px,
};
use gpui_base::input::{IndentInline, Input, InputAccessibility, InputState, OutdentInline};
use overterm_text::{
    Cancel, Change, Edit, Finder, Kind, LineEnding, Query, Rope, Selection, joined,
};

use crate::bridge::sorted;
use crate::keys;
use crate::pane::EditorPane;
use crate::picker::field_style;

/// More than so many are made as so many, with what is between them: the text
/// and all that follows it take each in turn, and the person waits.
const AT_ONCE: usize = 5_000;

/// The bar's second row.
pub(crate) struct Replacing {
    field: Entity<InputState>,
    working: Option<Working>,
}

/// All are being looked for.
struct Working {
    cancel: Cancel,
    _task: Task<()>,
}

impl Drop for Working {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// What replaces all of them, and the same as fewer changes where they are
/// very many.
pub(crate) struct Made {
    all: Vec<Change>,
    fewer: Option<Vec<Change>>,
}

impl Made {
    /// Takes as long as reading the text. What is wrong is said, but for what
    /// the bar says already.
    pub fn of(
        query: &Query,
        text: &Rope,
        parts: &[Selection],
        with: &str,
        cancel: &Cancel,
    ) -> Result<Self, Option<&'static str>> {
        let finder = Finder::new(query).map_err(|_| None)?.ok_or(None)?;
        let finder = finder.with_new_line(LineEnding::for_new_lines(text));
        let all = finder.replace_in(text, parts, with, cancel);
        let all = all.ok_or(Some("That would be more text than there is room for"))?;
        let fewer = (all.len() > AT_ONCE).then(|| joined(&all, text, AT_ONCE));
        Ok(Self { all, fewer })
    }
}

impl Replacing {
    pub fn text(&self, cx: &gpui::App) -> String {
        self.field.read(cx).text().to_string()
    }
}

impl EditorPane {
    /// Opens the bar with its second row, or that one in the bar.
    pub(crate) fn replace(
        &mut self,
        _: &keys::Replace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.is_none() || !self.can_edit() {
            self.find(window, cx);
        }
        if !self.can_edit() {
            return;
        }
        self.show_replacing(window, cx);
        // What to look for comes first.
        let Some(search) = &self.search else { return };
        if !search.field.read(cx).text().to_string().is_empty()
            && let Some(replacing) = &search.replacing
        {
            focus(&replacing.field, window, cx);
        }
    }

    fn show_replacing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let with = self.replaced_with.clone();
        let Some(search) = &mut self.search else { return };
        if search.replacing.is_none() {
            let field = cx.new(|cx| {
                let mut field =
                    InputState::new(window, cx).placeholder("Replace").context_menu(false);
                let label = Some("Replace with".into());
                field.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(label),
                );
                field.set_value(with, window, cx);
                field
            });
            search.replacing = Some(Replacing { field, working: None });
        }
        cx.notify();
    }

    /// The bar's arrow.
    pub(crate) fn toggle_replacing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let Some(replacing) = search.replacing.take() else {
            return self.show_replacing(window, cx);
        };
        self.replaced_with = replacing.text(cx);
        // The keyboard isn't to be nobody's.
        let field = search.field.clone();
        focus(&field, window, cx);
        cx.notify();
    }

    /// From one of the two fields to the other.
    pub(crate) fn next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let Some(replacing) = &search.replacing else { return cx.propagate() };
        let is_there = replacing.field.focus_handle(cx).is_focused(window);
        let other = if is_there { &search.field } else { &replacing.field };
        focus(&other.clone(), window, cx);
    }

    /// Return in the bar: the next match, or in the second row this one is
    /// replaced first.
    pub(crate) fn enter_in_bar(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let replacing = self.search.as_ref().and_then(|search| search.replacing.as_ref());
        let is_there = replacing.is_some_and(|one| one.field.focus_handle(cx).is_focused(window));
        if is_there && !back {
            self.replace_one(window, cx);
        } else {
            self.choose(!back, window, cx);
        }
    }

    /// The match that is selected, and on to the next; the first time only
    /// there, for the person to see it.
    pub(crate) fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        let active = self.places(cx).swap_remove(0).0;
        let Some(search) = &self.search else { return };
        let Some(replacing) = &search.replacing else { return };
        // None while a new query is looked for, or is no pattern.
        let Some(finder) = search.finder.clone() else { return };
        let mut changes = Vec::new();
        if search.chosen.as_ref() == Some(&active) {
            let text = self.text();
            let finder = finder.with_new_line(LineEnding::for_new_lines(text));
            let with = replacing.text(cx);
            let here = finder.replace_all(text, active.clone(), &with, &Cancel::default());
            changes = here.unwrap_or_default();
            // An edit may have made another match of it.
            changes.retain(|change| change.range == active);
        }
        if let [change] = &changes[..] {
            let end = change.range.start + change.text.len();
            let caret: Selection = end..end;
            let edit = Edit { changes, selections: vec![caret] };
            self.edit(edit, Kind::Command, window, cx);
        }
        self.choose(true, window, cx);
    }

    pub(crate) fn replace_all(
        &mut self,
        _: &keys::ReplaceAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let can_edit = self.can_edit();
        let buffer = self.document.buffer();
        let (text, version) = (buffer.text().clone(), buffer.version());
        let Some(search) = self.search.as_mut().filter(|_| can_edit) else {
            return cx.propagate();
        };
        let parts = search.parts(&text);
        let query = search.query.clone();
        let Some(replacing) = &mut search.replacing else { return cx.propagate() };
        if replacing.working.is_some() || query.text.is_empty() {
            return;
        }
        let with = replacing.text(cx);
        let cancel = Cancel::default();
        let cancelled = cancel.clone();
        let made = cx
            .background_executor()
            .spawn(async move { Made::of(&query, &text, &parts, &with, &cancelled) });
        let task = cx.spawn_in(window, async move |pane, cx| {
            let made = made.await;
            let _ =
                Self::in_window(&pane, cx, |pane, window, cx| pane.made(version, made, window, cx));
        });
        replacing.working = Some(Working { cancel, _task: task });
        cx.notify();
    }

    /// Whether what is to be put in is still being made.
    pub(crate) fn is_replacing(&self) -> bool {
        let replacing = self.search.as_ref().and_then(|search| search.replacing.as_ref());
        replacing.is_some_and(|replacing| replacing.working.is_some())
    }

    pub(crate) fn made(
        &mut self,
        version: u64,
        made: Result<Made, Option<&'static str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(replacing) = self.search.as_mut().and_then(|search| search.replacing.as_mut()) {
            replacing.working = None;
        }
        cx.notify();
        let Made { all, fewer } = match made {
            Ok(made) => made,
            Err(Some(why)) => return self.say(why, cx),
            Err(None) => return,
        };
        if self.document.buffer().version() != version || !self.can_edit() {
            return self.say("The text was edited meanwhile: nothing was replaced", cx);
        }
        let words = match all.len() {
            0 => return self.say("There is nothing to replace", cx),
            1 => "Replaced 1 match".to_owned(),
            count => format!("Replaced {count} matches"),
        };
        let selections = sorted(&self.standing(cx));
        let mut edit = Edit::carrying(all, &selections);
        if let Some(fewer) = fewer {
            let all = std::mem::replace(&mut edit.changes, fewer);
            cx.background_executor().spawn(async move { drop(all) }).detach();
        }
        self.edit(edit, Kind::Command, window, cx);
        self.say(words, cx);
    }

    /// What opens and closes the second row. None where nothing is written.
    pub(crate) fn replacing_arrow(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_open = self.search.as_ref()?.replacing.is_some();
        self.can_edit().then(|| {
            self.button("replacing", if is_open { "▾" } else { "▸" }, "Replace")
                .aria_expanded(is_open)
                .on_click(cx.listener(|pane, _, window, cx| pane.toggle_replacing(window, cx)))
                .into_any_element()
        })
    }

    pub(crate) fn replacing_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let replacing = self.search.as_ref()?.replacing.as_ref().filter(|_| self.can_edit())?;
        replacing.field.update(cx, |field, _| field.set_editor_style(field_style(&self.look)));
        let is_working = replacing.working.is_some();
        let all: SharedString = if is_working { "…" } else { "All" }.into();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                // Under the other field: as wide as the arrow before that.
                .child(div().w(px(ARROW)).flex_none())
                .child(div().w(px(FIELD)).overflow_hidden().child(Input::new(&replacing.field)))
                .child(
                    self.button("replace", "Replace", "Replace")
                        .on_click(cx.listener(|pane, _, window, cx| pane.replace_one(window, cx))),
                )
                .child(self.button("replace-all", all, "Replace All").on_click(cx.listener(
                    |pane, _, window, cx| pane.replace_all(&keys::ReplaceAll, window, cx),
                ))),
        )
    }

    pub(crate) fn tab_in_bar(
        &mut self,
        _: &IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_field(window, cx);
    }

    pub(crate) fn back_tab_in_bar(
        &mut self,
        _: &OutdentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_field(window, cx);
    }
}

/// How wide the bar's arrow is, and each of its fields.
pub(crate) const ARROW: f32 = 20.;
pub(crate) const FIELD: f32 = 200.;

/// With all that is in it selected, to be typed over.
pub(crate) fn focus(field: &Entity<InputState>, window: &mut Window, cx: &mut Context<EditorPane>) {
    field.update(cx, |field, cx| {
        let end = field.text().len();
        field.set_selections(vec![(0..end, false)], cx);
        field.focus(window, cx);
    });
}
