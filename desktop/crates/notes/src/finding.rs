//! Words looked for in the reading view: a bar over the page, and the page's own
//! search, which marks what it finds, brings it into view and goes round.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, KeyBinding, KeyBindingContextPredicate,
    Subscription, Window, actions, div, prelude::*, px,
};
use overterm_field::edit::{Find, Redo, Undo};
use overterm_field::{Field, FieldColors, FieldEvent, chosen, here};
use overterm_notes::vault::Kind;
use overterm_webview::quoted;
use overterm_window::Workspace;

use crate::reader::Reader;

actions!(note, [FindNext, FindPrevious]);

/// The reading view's place for its keys, the bar's in it.
pub(crate) const PLACE: &str = "OvertermNote";

/// The editor's, where the same command is.
#[cfg(target_os = "macos")]
const KEYS: [&[&str]; 5] =
    [&["cmd-f"], &["cmd-g", "f3"], &["cmd-shift-g", "shift-f3"], &["cmd-z"], &["cmd-shift-z"]];
#[cfg(not(target_os = "macos"))]
const KEYS: [&[&str]; 5] =
    [&["ctrl-f"], &["f3"], &["shift-f3"], &["ctrl-z"], &["ctrl-y", "ctrl-shift-z"]];

/// Undo and Redo are the text's behind the page: who has both answers them.
const COMMANDS: [&str; 5] =
    ["edit.find", "editor.findNext", "editor.findPrevious", "edit.undo", "edit.redo"];

/// The keys of the reading view, ours or those the person chose. The app calls it again
/// after it has cleared all of them.
pub fn bind_keys(cx: &mut App) {
    let place = Rc::new(KeyBindingContextPredicate::parse(PLACE).expect("a name"));
    let mut all = Vec::new();
    for (id, keys) in COMMANDS.iter().zip(KEYS) {
        for key in chosen::keys(id, keys, cx) {
            let key = chosen::heard(&key, cx);
            let action: Box<dyn gpui::Action> = match *id {
                "edit.find" => Box::new(Find),
                "editor.findNext" => Box::new(FindNext),
                "edit.undo" => Box::new(Undo),
                "edit.redo" => Box::new(Redo),
                _ => Box::new(FindPrevious),
            };
            all.extend(KeyBinding::load(&key, action, Some(place.clone()), true, None, cx));
        }
    }
    cx.bind_keys(all);
}

/// The bar.
pub(crate) struct Finding {
    pub field: Entity<Field>,
    pub is_shown: bool,
    /// Whether the last search found anything; none before one.
    pub found: Option<bool>,
    /// Only the last search's answer is said.
    asked: u64,
    _hears: Subscription,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// The words are being typed: what is found stays while it is still that.
    Here,
    On,
    Back,
}

impl Reader {
    fn field_colors(&self) -> FieldColors {
        let color = |name: &str| self.look.color(name);
        let selection = color("accent").opacity(0.4);
        FieldColors { text: color("fg"), dim: color("muted"), selection }
    }

    /// Another theme: the bar's field has it too.
    pub(crate) fn color_find(&self, cx: &mut Context<Self>) {
        if let Some(finding) = &self.finding {
            let colors = self.field_colors();
            finding.field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
    }

    /// The bar shown, the keyboard in it.
    pub(crate) fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.kind, Kind::Canvas | Kind::Drawing) {
            // The page's search would scroll its plane away from under the cards, and
            // Excalidraw has one of its own.
            return;
        }
        if self.finding.is_none() {
            let colors = self.field_colors();
            let field = cx.new(|cx| {
                let mut field = Field::new("Find in Note", cx);
                field.colors = colors;
                field
            });
            let hears =
                here::subscribe(&field, window, cx, |this: &mut Self, field, event, w, cx| {
                    match event {
                        FieldEvent::Changed => this.search(Way::Here, cx),
                        FieldEvent::Entered(true) => this.search(Way::Back, cx),
                        FieldEvent::Entered(false) => this.search(Way::On, cx),
                        FieldEvent::Escaped => this.leave_find(w, cx),
                        event => {
                            // Its clipboard is the window's.
                            let (field, event) = (field.clone(), event.clone());
                            w.defer(cx, move |window, cx| {
                                if let Some(it) = window.root::<Workspace>().flatten() {
                                    it.update(cx, |it, cx| it.field_said(&field, &event, cx));
                                }
                            });
                        }
                    }
                });
            self.finding =
                Some(Finding { field, is_shown: false, found: None, asked: 0, _hears: hears });
        }
        let Some(finding) = &mut self.finding else { return };
        finding.is_shown = true;
        let field = finding.field.clone();
        // The page may have it, which the window doesn't know at once.
        if let Some(view) = &self.view {
            view.give_keyboard_back();
        }
        field.update(cx, |it, cx| it.select_all(cx));
        window.focus(&field.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn find_next(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_words = |it: &Finding| it.is_shown && !it.field.read(cx).text().is_empty();
        if !self.finding.as_ref().is_some_and(has_words) {
            return self.find(window, cx);
        }
        self.search(if backwards { Way::Back } else { Way::On }, cx);
    }

    /// The bar goes, and the keyboard is the page's.
    pub(crate) fn leave_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(finding) = self.finding.as_mut().filter(|it| it.is_shown) else { return };
        (finding.is_shown, finding.found) = (false, None);
        finding.asked += 1;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn search(&mut self, way: Way, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else { return };
        finding.asked += 1;
        finding.found = None;
        cx.notify();
        let (words, asked) = (finding.field.read(cx).text().to_owned(), finding.asked);
        if words.is_empty() {
            return self.run("getSelection().removeAllRanges()".into());
        }
        let script = script(&words, way);
        #[cfg(test)]
        self.ran.push(script.clone());
        let Some(answer) = self.view.as_ref().map(|it| it.evaluate(&script)) else { return };
        cx.spawn(async move |this, cx| {
            let found = matches!(answer.await, Ok(Ok(said)) if said.trim() == "true");
            let _ = this.update(cx, |this, cx| this.found(asked, found, cx));
        })
        .detach();
    }

    fn found(&mut self, asked: u64, found: bool, cx: &mut Context<Self>) {
        if let Some(finding) = self.finding.as_mut().filter(|it| it.asked == asked) {
            finding.found = Some(found);
            cx.notify();
        }
    }

    /// The bar, a row above the page: the page is the system's, over what is drawn here.
    pub(crate) fn find_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let finding = self.finding.as_ref().filter(|it| it.is_shown)?;
        let color = |name: &str| self.look.color(name);
        let hover = color("border");
        let part = |id: &'static str, label: &'static str, shown: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label)
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .hover(move |it| it.bg(hover))
                .child(shown)
        };
        let field = div()
            .w(px(220.0))
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(color("border"))
            .bg(color("bg"))
            .child(finding.field.clone());
        let missing = (finding.found == Some(false))
            .then(|| div().text_color(color("muted")).child("Not found"));
        let back = part("find previous", "Previous Match", "↑")
            .on_click(cx.listener(|this, _, w, cx| this.find_next(true, w, cx)));
        let on = part("find next", "Next Match", "↓")
            .on_click(cx.listener(|this, _, w, cx| this.find_next(false, w, cx)));
        let done = part("find done", "Done", "Done")
            .on_click(cx.listener(|this, _, w, cx| this.leave_find(w, cx)));
        let bar = div()
            .id("find in note")
            .debug_selector(|| "find in note".into())
            .role(Role::Group)
            .aria_label("Find in Note")
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(color("border"))
            .bg(color("surface"))
            .children(missing)
            .child(field)
            .child(back)
            .child(on)
            .child(done);
        Some(bar.into_any_element())
    }
}

/// Answers whether the page has the words, in capitals or not.
fn script(words: &str, way: Way) -> String {
    let (words, back) = (quoted(words), way == Way::Back);
    // From where the found begins, for the next letter of it.
    let stays = if way == Way::Here { "if (at.rangeCount) at.collapseToStart(); " } else { "" };
    format!(
        "(() => {{ const at = getSelection(); {stays}return find({words}, false, {back}, true); }})()"
    )
}

#[cfg(test)]
pub(crate) fn finds(words: &str, typed: bool, back: bool) -> String {
    script(
        words,
        if typed {
            Way::Here
        } else if back {
            Way::Back
        } else {
            Way::On
        },
    )
}
