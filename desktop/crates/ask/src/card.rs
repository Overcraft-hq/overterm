use gpui::accesskit::Role;
use gpui::{
    App, BoxShadow, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight, Hsla, MouseButton,
    Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, Window, black, canvas, div,
    prelude::*, px, rgb,
};
use overterm_bridge::{AnswerError, Reply, Request};
use overterm_field::{Field, FieldEvent};
use overterm_window::{ChromeTheme, Icon, icon};

use crate::sight::Sight;

const WIDE: Pixels = px(460.0);
/// The detail is this high at most, and scrolls.
const HIGH: Pixels = px(200.0);
/// Nearer than this the end is in sight.
const NEAR: Pixels = px(2.0);

/// As the window has what waits for the person, and what failed.
const WAITING: u32 = 0xff9f0a;
const GRAVE: u32 = 0xdb3b36;

/// What it is drawn with. It is told: a card may lie in another window by now than the
/// one it was made in, and none is asked while another is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub theme: ChromeTheme,
    /// The font of commands and names.
    pub letters: SharedString,
    /// How many of the pane's agent wait behind this one.
    pub behind: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardEvent {
    /// A button was pressed. The card stays until it is taken away.
    Pressed(Reply),
    /// Whoever typed the name is done: the keyboard goes back to where it was.
    Left,
}

/// One question. Made for it, and never given another.
pub struct Card {
    request: Request,
    look: Look,
    /// Where a name has to be typed.
    pub(crate) name: Option<Entity<Field>>,
    detail: ScrollHandle,
    /// The end of the detail was in sight.
    is_read: bool,
    /// It has to be scrolled for that.
    is_long: bool,
    /// The button that the pointer went down on, if it could be pressed then.
    down: Option<usize>,
    /// Why the last answer wasn't taken.
    pub(crate) refused: Option<AnswerError>,
    _typing: Option<Subscription>,
}

impl EventEmitter<CardEvent> for Card {}

fn color(it: u32) -> Hsla {
    rgb(it).into()
}

/// What became of a press on a button by its place (`Card::press_at`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Taken,
    /// It can't be pressed yet: the question hasn't all been seen.
    NotYet,
    /// There is no such button.
    Missing,
}

/// What a button says, and what its press is.
struct Way {
    says: SharedString,
    reply: Reply,
    is_grave: bool,
}

impl Card {
    pub fn new(request: Request, look: Look, cx: &mut Context<Self>) -> Self {
        let typed = request.question.typed_name.clone();
        let name = typed.map(|name| cx.new(|cx| Field::new(name, cx)));
        let typing = name.as_ref().map(|name| {
            cx.subscribe(name, |this, _, event, cx| match event {
                FieldEvent::Changed => {
                    this.refused = None;
                    cx.notify();
                }
                // Return says nothing: a yes is a press on what says it.
                FieldEvent::Escaped => cx.emit(CardEvent::Left),
                _ => {}
            })
        });
        Self {
            request,
            look,
            name,
            detail: ScrollHandle::new(),
            is_read: false,
            is_long: false,
            down: None,
            refused: None,
            _typing: typing,
        }
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            cx.notify();
        }
    }

    /// The bridge didn't take the answer, and still waits.
    pub fn refused(&mut self, why: AnswerError, cx: &mut Context<Self>) {
        self.refused = Some(why);
        cx.notify();
    }

    fn typed(&self, cx: &App) -> String {
        self.name.as_ref().map(|name| name.read(cx).text().to_owned()).unwrap_or_default()
    }

    /// The no first, then the yes that the question is about, then its other ones.
    fn ways(&self, cx: &App) -> Vec<Way> {
        let question = &self.request.question;
        let way =
            |says: &str, reply, is_grave| Way { says: says.to_owned().into(), reply, is_grave };
        let is_grave = question.destroys || question.critical || question.production;
        let mut ways = vec![way(&question.cancel, Reply::No, false)];
        let choices = question.choices.iter().enumerate();
        ways.extend(choices.map(|(at, says)| way(says, Reply::Choice(at), is_grave)));
        ways.insert(1, way(&question.button, Reply::Yes(self.typed(cx)), is_grave));
        ways
    }

    /// Whether what says yes can be pressed, as far as the question goes.
    fn is_open(&self, cx: &App) -> bool {
        let typed = self.typed(cx);
        self.is_read && (self.name.is_none() || !typed.trim().is_empty())
    }

    /// The button at `at`, in the order drawn (`answer-<at>`), pressed as a click on it:
    /// a scenario's in a real window, where nothing says where it is drawn. A yes still
    /// only once all of the question was read: until it has been drawn, a press on it
    /// is `Pressed::NotYet`, as a click would do nothing.
    pub fn press_at(&mut self, at: usize, cx: &mut Context<Self>) -> Pressed {
        let Some(way) = self.ways(cx).into_iter().nth(at) else { return Pressed::Missing };
        if way.reply != Reply::No && !self.is_open(cx) {
            return Pressed::NotYet;
        }
        self.press(way.reply, cx);
        Pressed::Taken
    }

    fn press(&mut self, reply: Reply, cx: &mut Context<Self>) {
        if reply != Reply::No && !self.is_open(cx) {
            return;
        }
        cx.emit(CardEvent::Pressed(reply));
    }

    fn button(
        &self,
        at: usize,
        way: Way,
        is_ready: bool,
        sight: &Entity<Sight>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Way { says, reply, is_grave } = way;
        let theme = &look.theme;
        let is_no = reply == Reply::No;
        let can = is_ready && (is_no || self.is_open(cx));
        let (ground, text) = match (is_no, is_grave) {
            (true, _) => (theme.tab, theme.text),
            (false, true) => (color(GRAVE), gpui::white()),
            (false, false) => (theme.accent, gpui::white()),
        };
        let hovered = if is_no { theme.row_hovered } else { ground.opacity(0.85) };
        let sight = sight.clone();
        div()
            .id(("answer", at))
            .debug_selector(move || format!("answer-{at}"))
            .role(Role::Button)
            .aria_label(says.clone())
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(ground)
            .text_color(text)
            .when(is_no, |it| it.border_1().border_color(theme.border))
            .when(can, |it| it.hover(move |it| it.bg(hovered)))
            .when(!can, |it| it.opacity(0.45))
            .child(says)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.down = can.then_some(at)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // The pointer went down on it, and it could be pressed by then.
                let was_meant = match event {
                    ClickEvent::Mouse(_) => this.down.take() == Some(at),
                    _ => true,
                };
                let now = cx.background_executor().now();
                if was_meant && sight.read(cx).is_long_enough(now) {
                    this.press(reply.clone(), cx);
                }
            }))
    }

    /// Who asks, and what about.
    fn head(&self, look: &Look) -> Div {
        let (theme, question) = (&look.theme, &self.request.question);
        let behind = (look.behind > 0).then(|| {
            div().flex_none().text_color(theme.text3).child(format!("{} more", look.behind))
        });
        let mark = question.production.then(|| {
            div()
                .flex_none()
                .px(px(6.0))
                .rounded(px(4.0))
                .bg(color(GRAVE))
                .text_color(gpui::white())
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .child("PRODUCTION")
        });
        let who = div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .text_size(px(11.0))
            .text_color(theme.text2)
            .child(icon(Icon::WAITS, px(12.0), color(WAITING)))
            .child(div().flex_1().min_w_0().child(self.request.asker.clone()))
            .children(behind);
        let scope = question.scope.clone();
        let about = (scope.is_some() || mark.is_some()).then(|| {
            let scope = div().min_w_0().font_family(look.letters.clone()).children(scope);
            div().flex().items_center().gap(px(8.0)).children(mark).child(scope)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(who)
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(question.title.clone()),
            )
            .children(about)
    }

    /// All that is to be read before a yes: the app's words, then the agent's, which
    /// are said to be its own.
    fn detail(&self, look: &Look) -> Option<Stateful<Div>> {
        let (theme, question) = (&look.theme, &self.request.question);
        let lines = |text: &str| {
            let line = |it: &str| div().min_h(px(17.0)).child(it.to_owned());
            div().flex().flex_col().children(text.lines().map(line).collect::<Vec<_>>())
        };
        let detail = (!question.detail.is_empty())
            .then(|| lines(&question.detail).font_family(look.letters.clone()).text_size(px(12.0)));
        let words = question.words.as_ref().map(|words| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text2)
                        .child("The agent's words, not Overterm's:"),
                )
                .child(
                    lines(words).pl(px(9.0)).border_l_2().border_color(color(WAITING).opacity(0.7)),
                )
        });
        (detail.is_some() || words.is_some()).then(|| {
            div()
                .id("detail")
                .debug_selector(|| "detail".to_owned())
                .flex()
                .flex_col()
                .gap(px(10.0))
                .max_h(HIGH)
                .overflow_y_scroll()
                .track_scroll(&self.detail)
                .line_height(px(17.0))
                .children(detail)
                .children(words)
        })
    }

    /// Called as it is drawn: how much of the detail is still below.
    fn look_for_the_end(&mut self, cx: &mut Context<Self>) {
        let is_below = self.detail.max_offset().y + self.detail.offset().y > NEAR;
        if self.is_read || (is_below && self.is_long) {
            return;
        }
        (self.is_read, self.is_long) = (!is_below, self.is_long || is_below);
        // This frame is nearly done: the next one shows it.
        cx.spawn(async move |this, cx| this.update(cx, |_, cx| cx.notify())).detach();
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look.clone();
        let theme = look.theme;
        let sight = window.use_keyed_state(("sight", self.request.id), cx, |_, _| Sight::default());
        let is_ready = sight.read(cx).is_long_enough(cx.background_executor().now());

        let name =
            self.name.clone().map(|field| {
                let wanted = self.request.question.typed_name.clone().unwrap_or_default();
                let is_wrong = self.refused == Some(AnswerError::NotTheName);
                let edge = if is_wrong { color(GRAVE) } else { theme.border };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(div().text_color(theme.text2).child(format!("Type {wanted} for a yes.")))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(edge)
                            .bg(theme.term)
                            .font_family(look.letters.clone())
                            .child(field),
                    )
                    .children(is_wrong.then(|| {
                        div().text_color(color(GRAVE)).child(format!("That isn't {wanted}."))
                    }))
            });
        let gone = (self.refused == Some(AnswerError::Over))
            .then(|| div().text_color(theme.text2).child("Nobody waits for this answer any more."));
        // It keeps its line when it was read: the buttons stay where they are.
        let more = self.is_long.then(|| {
            div()
                .text_color(theme.text2)
                .text_size(px(11.0))
                .when(self.is_read, |it| it.invisible())
                .child("There is more below. Read to the end for a yes.")
        });
        let ways = self.ways(cx).into_iter().enumerate();
        let buttons: Vec<_> =
            ways.map(|(at, way)| self.button(at, way, is_ready, &sight, &look, cx)).collect();

        let this = cx.entity();
        let watched = canvas(
            move |place, window, cx| {
                // What is cut off is a question that nobody can have read.
                let seen = window.content_mask().bounds.intersect(&place);
                let is_seen = window.is_window_active() && seen == place;
                sight.update(cx, |it, cx| it.drawn([place, window.bounds()], is_seen, cx));
                this.update(cx, |it, cx| it.look_for_the_end(cx));
            },
            |_, (), _, _| {},
        );
        let shadow = BoxShadow::new(px(0.), px(6.), black().opacity(0.35)).blur_radius(px(18.));
        let question = &self.request.question;
        let edge =
            if question.production || question.critical { color(GRAVE) } else { color(WAITING) };
        div()
            .id(("question", self.request.id))
            .role(Role::AlertDialog)
            .aria_label(format!("{}: {}", self.request.asker, question.title))
            .relative()
            .occlude()
            .w_full()
            .max_w(WIDE)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(14.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(edge.opacity(0.7))
            .bg(theme.menu)
            .shadow(vec![shadow])
            .text_size(px(12.0))
            .text_color(theme.text)
            .map(deaf)
            .child(self.head(&look))
            .children(self.detail(&look))
            .children(more)
            .children(name)
            .children(gone)
            .child(div().flex().flex_wrap().justify_end().gap(px(8.0)).children(buttons))
            // The last: by then it is known how much of the detail is below.
            .child(watched.absolute().top_0().left_0().size_full())
    }
}

/// A press on it is none on the terminal below, and takes the keyboard from nobody.
fn deaf(card: Stateful<Div>) -> Stateful<Div> {
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle].into_iter().fold(
        card,
        |card, button| {
            card.on_mouse_down(button, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
        },
    )
}
