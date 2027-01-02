//! What is asked over the window before something can't be undone, or reaches
//! what others use: what is about to happen, in lines, and a yes that may want
//! a name. Nothing of the window hears a key or a press until it is answered.
//! It isn't in the window's own part of the tree, so no key of a page or of a
//! terminal has to be held back: none gets there.

use std::rc::Rc;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, FontWeight, KeyDownEvent,
    MouseButton, Render, SharedString, Subscription, Window, deferred, div, point, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};

use crate::card::tip;
use crate::popover::push;
use crate::theme::{ChromeTheme, color, status};
use crate::workspace::Workspace;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confirmation {
    pub title: SharedString,
    /// Where it happens: a tab, a root, a cluster.
    pub scope: Option<SharedString>,
    /// The scope is said in red: what others use, or what ends for good.
    pub is_grave: bool,
    /// Over the lines: that it is asked again, and why.
    pub note: Option<SharedString>,
    /// One that begins with two spaces belongs to the one above it.
    pub lines: Vec<SharedString>,
    /// Boxes that may be ticked with the yes, one of each line.
    pub ticks: Vec<SharedString>,
    /// A box to tick before there can be a yes.
    pub agreement: Option<SharedString>,
    /// What has to be typed, to the letter, before there can be a yes.
    pub typed: Option<SharedString>,
    /// What the yes is called.
    pub button: SharedString,
    /// What the no is called, where that isn't Cancel.
    pub refusal: Option<SharedString>,
    /// Return says no to it, and only a press says yes: unless a name was
    /// typed, which is a yes already.
    pub is_destructive: bool,
}

type Say = Rc<dyn Fn(bool, &mut Window, &mut App)>;
/// None for a no, else which of the ticks were made.
type Answered = Box<dyn FnOnce(Option<Vec<usize>>, &mut Window, &mut App)>;

pub(crate) struct Confirming {
    asks: Confirmation,
    field: Option<Entity<Field>>,
    agrees: bool,
    /// Whether each of the ticks is made.
    ticked: Vec<bool>,
    theme: ChromeTheme,
    focus: FocusHandle,
    say: Say,
    _listening: Option<Subscription>,
}

/// The question that stands, who hears of the answer, and what had the
/// keyboard before.
pub(crate) struct Stands {
    pub view: Entity<Confirming>,
    answered: Answered,
    before: Option<FocusHandle>,
}

impl Workspace {
    /// Asks over the whole window. `answered` hears whether it was a yes, once;
    /// a question that stands there already is answered with no.
    pub fn confirm(
        &mut self,
        asks: Confirmation,
        answered: impl FnOnce(bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answered = |ticked: Option<_>, window: &mut Window, cx: &mut App| {
            answered(ticked.is_some(), window, cx);
        };
        self.confirm_ticked(asks, answered, window, cx);
    }

    /// The same where there is something to tick: a yes says which were, by their places.
    pub fn confirm_ticked(
        &mut self,
        asks: Confirmation,
        answered: impl FnOnce(Option<Vec<usize>>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.decide(false, window, cx);
        let before = window.focused(cx);
        let (theme, this) = (self.theme, cx.entity().downgrade());
        let view = cx.new(|cx| {
            let say = move |yes, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |it, cx| it.decide(yes, window, cx));
            };
            Confirming::new(asks, theme, say, window, cx)
        });
        self.confirming = Some(Stands { view, answered: Box::new(answered), before });
        cx.notify();
    }

    /// What is asked over the window now.
    pub fn confirmation<'a>(&self, cx: &'a App) -> Option<&'a Confirmation> {
        self.confirming.as_ref().map(|it| &it.view.read(cx).asks)
    }

    /// The question goes, the keyboard is where it was, and whoever asked hears.
    pub(crate) fn decide(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stood) = self.confirming.take() else { return };
        if let Some(before) = &stood.before {
            window.focus(before, cx);
        }
        let Stands { view, answered, .. } = stood;
        // Only then can the view be read: it may be the one that says it.
        window.defer(cx, move |window, cx| {
            let yes = yes.then(|| {
                let ticked = view.read(cx).ticked.iter().enumerate();
                ticked.filter(|it| *it.1).map(|it| it.0).collect()
            });
            answered(yes, window, cx);
        });
        cx.notify();
    }
}

impl Confirming {
    /// It has the keyboard from now on: the name's field, or the question.
    fn new(
        asks: Confirmation,
        theme: ChromeTheme,
        say: impl Fn(bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // Empty: a dim name in it would look as if it were typed.
        let field = asks.typed.as_ref().map(|_| cx.new(|cx| Field::new("", cx)));
        let _listening = field.as_ref().map(|field| {
            here::subscribe(field, window, cx, |this: &mut Self, _, event, window, cx| {
                match event {
                    // Whoever typed the name has said it: Return is a yes there.
                    FieldEvent::Entered(_) => this.say_yes(window, cx),
                    FieldEvent::Escaped => (this.say)(false, window, cx),
                    _ => cx.notify(),
                }
            })
        });
        let (agrees, ticked) = (false, vec![false; asks.ticks.len()]);
        let mut this =
            Self { asks, field, agrees, ticked, theme, focus, say: Rc::new(say), _listening };
        this.apply(&theme, cx);
        this.take_keyboard(window, cx);
        this
    }

    pub(crate) fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        if let Some(field) = &self.field {
            let selection = theme.accent.opacity(0.4);
            let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            field.update(cx, |it, _| it.colors = colors);
        }
        cx.notify();
    }

    fn take_keyboard(&self, window: &mut Window, cx: &mut App) {
        let first = self.field.as_ref().map(|it| it.focus_handle(cx));
        window.focus(&first.unwrap_or(self.focus.clone()), cx);
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn write(&self, name: &str, cx: &mut Context<Self>) {
        if let Some(field) = &self.field {
            field.update(cx, |it, cx| it.set_text(name, cx));
        }
        cx.notify();
    }

    fn has_name(&self, cx: &App) -> bool {
        let typed = self.field.as_ref().map(|it| it.read(cx).text());
        typed == self.asks.typed.as_deref()
    }

    /// Why there can't be a yes yet.
    fn lacks(&self, cx: &App) -> Option<&'static str> {
        if self.asks.agreement.is_some() && !self.agrees {
            return Some("Its box isn’t ticked yet");
        }
        (!self.has_name(cx)).then_some("The name isn’t typed yet")
    }

    fn say_yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.lacks(cx) {
            None => (self.say)(true, window, cx),
            // A press took the keyboard, and the name is still to be typed.
            Some(_) if !self.has_name(cx) => self.take_keyboard(window, cx),
            Some(_) => {}
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_plain = !event.keystroke.modifiers.modified();
        match &*event.keystroke.key {
            // Wherever in it the keyboard is.
            "escape" if is_plain => (self.say)(false, window, cx),
            // Not the field's, nor a button's that the Tab key came to.
            "enter" if is_plain && self.focus.is_focused(window) => {
                match self.asks.is_destructive {
                    true => (self.say)(false, window, cx),
                    false => self.say_yes(window, cx),
                }
            }
            // It goes on: a letter that is stopped here never gets into the field.
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A box with its words beside it. `flip` changes what it says.
    fn tick(
        &self,
        id: SharedString,
        words: &SharedString,
        is_on: bool,
        flip: impl Fn(&mut Self) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let ground = if is_on { theme.accent } else { theme.icon };
        let square = div()
            .flex_none()
            .mt(px(2.0))
            .size(px(13.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(ground);
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(Role::CheckBox)
            .aria_label(words.clone())
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .flex()
            .flex_none()
            .gap(px(8.0))
            .child(square)
            .child(div().flex_1().min_w_0().child(words.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(this);
                cx.notify();
            }))
            .into_any_element()
    }

    fn name(&self) -> Option<AnyElement> {
        let (theme, field) = (&self.theme, self.field.clone()?);
        let words = format!("Type {} to go on:", self.asks.typed.as_ref()?);
        let field = div()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .child(field);
        let words = div().text_color(theme.text2).child(words);
        let name = div().flex().flex_none().flex_col().gap(px(4.0)).child(words).child(field);
        Some(name.into_any_element())
    }
}

impl Render for Confirming {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Something behind it took the keyboard: a tab that opened, a program.
        if window.focused(cx).is_some() && !self.focus.contains_focused(window, cx) {
            let this = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                let _ = this.update(cx, |it, cx| it.take_keyboard(window, cx));
            });
        }
        let (theme, lacks, asks) = (self.theme, self.lacks(cx), self.asks.clone());
        let (red, may) = (color(status::FAILED), lacks.is_none());
        let lines = asks.lines.iter().map(|line| {
            let is_under = line.starts_with("  ");
            // One without words is a gap.
            let words = if line.is_empty() { " " } else { line.trim_start() };
            div()
                .flex_none()
                .when(is_under, |it| it.pl(px(14.0)).text_color(theme.text2))
                .child(words.to_owned())
        });
        let ticks: Vec<AnyElement> = asks
            .ticks
            .iter()
            .enumerate()
            .map(|(at, words)| {
                let flip = move |it: &mut Self| it.ticked[at] = !it.ticked[at];
                self.tick(format!("tick {at}").into(), words, self.ticked[at], flip, cx)
            })
            .collect();
        let agreement = asks.agreement.as_ref().map(|words| {
            let flip = |it: &mut Self| it.agrees = !it.agrees;
            self.tick("agree".into(), words, self.agrees, flip, cx)
        });
        let head = if asks.is_grave { red } else { theme.text2 };
        let refusal = asks.refusal.clone().unwrap_or_else(|| "Cancel".into());
        let no = push(refusal, asks.is_destructive && asks.typed.is_none(), &theme)
            .debug_selector(|| "say no".into())
            .on_click(cx.listener(|this, _, window, cx| (this.say)(false, window, cx)));
        let yes = push(asks.button.clone(), may && !asks.is_destructive, &theme)
            .debug_selector(|| "say yes".into())
            .when(asks.is_destructive && may, |it| it.text_color(red))
            .when_some(lacks, |it, lacks| it.opacity(0.5).tooltip(tip(lacks, &theme)))
            .on_click(cx.listener(|this, _, window, cx| this.say_yes(window, cx)));
        let size = window.viewport_size();
        let card = div()
            .id("confirmation")
            .debug_selector(|| "confirmation".into())
            .role(Role::AlertDialog)
            .aria_label(asks.title.clone())
            .w(px(520.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(96.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(
                div()
                    .flex_none()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(asks.title.clone()),
            )
            .children(asks.scope.clone().map(|it| div().flex_none().text_color(head).child(it)))
            .children(
                asks.note
                    .clone()
                    .map(|it| div().flex_none().text_color(theme.orange_text).child(it)),
            )
            .child(
                div()
                    .id("lines")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(3.0))
                    .overflow_y_scroll()
                    .children(lines)
                    .children(ticks),
            )
            .children(agreement)
            .children(self.name())
            .child(div().flex().flex_none().justify_end().gap(px(8.0)).child(no).child(yes));
        let over = div()
            .occlude()
            .w(size.width)
            .h(size.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.35))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // The keyboard stays where it is, whatever is pressed beside it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(card);
        deferred(gpui::anchored().position(point(px(0.0), px(0.0))).child(over)).with_priority(4)
    }
}
