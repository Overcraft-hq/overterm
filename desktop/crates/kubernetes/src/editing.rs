//! An object's YAML while a person edits it: one text a page, in memory and in no file. It
//! follows the object as long as nobody has typed in it, and says when the object changed
//! under what was typed. Whatever would lose the edits asks first.
//!
//! What is applied goes the way of every other change ([`crate::changing`]): it is tried by
//! the server, shown as a difference, asked about and sent once.

pub mod apart;

use std::rc::Rc;

use futures::future::FutureExt as _;
use gpui::{
    AnyElement, App, Context as Cx, Entity, Focusable, Global, Hsla, SharedString, Subscription,
    Task, UniformListScrollHandle, WeakEntity, Window, WindowId, div, prelude::*, px, uniform_list,
};
use overterm_editor::{EditorEvent, EditorPane, Look, Options, Save};
use overterm_kube::Context;
use overterm_kube::change::{Act, Edited, Several, Tried, Untried, spoken};
use overterm_kube_detail::detail::State;
use overterm_kube_detail::history::compare::{Change, Line};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::yaml::edit::{Buffer, Now};
use overterm_syntax::Language;
use overterm_window::{
    ChromeTheme, Closes, Confirmation, Going, Losing, Losses, Then, color, push, status, would_lose,
};

use crate::detail::view::{alone, bar, wrong};
use crate::detail::{From, history, text};
use crate::docs;
use crate::explain::Explained;
use crate::page::{Page, Shows};

const NOTHING: &str = "Nothing is changed in the text.";
const UNDER: &str = "The object changed on the server under your edits.";
const FIRST: &str = "The object changed on the server under your edits: say first whose text to \
                     go on with.";
const MOVED: &str = "The object changed on the server meanwhile, and nothing was changed. How it \
                     is now is being read.";
const MADE: &str = "It is made as it was applied. What was typed since isn't in it: edit the object \
                    itself for that.";
const LOST: &str = "They are in this window's memory only: no file has them, and no cluster.";

pub struct Edit {
    pub context: Context,
    /// One that is to be made has no name but in its text.
    pub place: Place,
    pub pane: Entity<EditorPane>,
    pub buffer: Buffer,
    /// Whether closing it would lose something.
    pub is_changed: bool,
    /// Another number after every change.
    changes: u64,
    /// The text that the last trial was of, and what it said while that is on screen.
    sent: String,
    pub tried: Option<Difference>,
    /// Why the last trial came to nothing.
    pub why: Option<String>,
    scroll: UniformListScrollHandle,
    /// What the cluster says of the field that the caret was in.
    pub explained: Option<Explained>,
    pub marks: Option<Task<()>>,
    _hears: [Subscription; 2],
}

/// What would become of the object.
pub struct Difference {
    pub lines: Rc<Vec<Line>>,
    pub tells: Vec<String>,
    widest: usize,
}

impl Difference {
    fn new(tried: &Tried) -> Self {
        Self {
            widest: text::widest(tried.lines.iter().map(|it| it.text.len())),
            lines: Rc::new(tried.lines.clone()),
            tells: tried.asked.tells().to_vec(),
        }
    }

    fn count(&self, change: Change) -> usize {
        self.lines.iter().filter(|it| it.change == change).count()
    }

    pub fn summed(&self) -> String {
        format!("+{} −{}", self.count(Change::Added), self.count(Change::Removed))
    }

    fn is_none(&self) -> bool {
        self.count(Change::Added) + self.count(Change::Removed) == 0
    }
}

impl Edit {
    fn is_of(&self, context: &Context, place: &Place) -> bool {
        self.place == *place
            && self.context.name == context.name
            && self.context.is_same_way(context)
    }

    /// Whether it is the text of an object that isn't there yet.
    pub fn is_new(&self) -> bool {
        self.place.name.is_empty()
    }

    /// What closing it would lose.
    fn is_lost(&self) -> String {
        match self.is_new() {
            true => format!("the text of a new {}", self.place.title),
            false => format!("the edits to {}", spoken(&self.place)),
        }
    }

    fn typed(&self, cx: &App) -> String {
        self.pane.read(cx).text().to_string()
    }

    fn weigh(&mut self, cx: &App) {
        self.is_changed = self.typed(cx) != self.buffer.base();
    }
}

/// The pages that there are, for what a window or the app takes with it.
#[derive(Default)]
struct Pages(Vec<WeakEntity<Page>>);

impl Global for Pages {}

pub fn known(page: WeakEntity<Page>, cx: &mut App) {
    if cx.try_global::<Pages>().is_none() {
        would_lose(|going, cx| Task::ready(losses(going, cx)), cx);
    }
    let pages = &mut cx.default_global::<Pages>().0;
    pages.retain(|it| it.upgrade().is_some());
    pages.push(page);
}

fn losses(going: &Going, cx: &App) -> Option<Losses> {
    let goes = |own: WindowId| match going.closes {
        Closes::App => true,
        Closes::Window => going.window == Some(own),
        Closes::Pane | Closes::Tab => false,
    };
    let pages = cx.try_global::<Pages>()?.0.iter().filter_map(|it| it.upgrade());
    let edits = pages.filter_map(|page| {
        let it = page.read(cx);
        let edit = it.edit.as_ref().filter(|edit| edit.is_changed && goes(it.own.window_id()))?;
        let of = format!("{} in {}", edit.is_lost(), edit.context.name);
        Some((format!("kubernetes-edit:{}", page.entity_id()), edit.changes, of))
    });
    let edits: Vec<_> = edits.collect();
    let there = edits.iter().map(|it| (it.0.clone(), it.1)).collect();
    let asks = move |new: &std::collections::BTreeSet<String>| {
        let of: Vec<_> =
            edits.into_iter().filter(|it| new.contains(&it.0)).map(|it| it.2).collect();
        (!of.is_empty()).then(|| Losing {
            title: format!("Discard {}?", of.join(", ")),
            detail: LOST.into(),
            answers: vec![("Discard".into(), Then::Goes), ("Keep Editing".into(), Then::Stays)],
            is_destructive: true,
        })
    };
    Some(Losses { there, asks: Box::new(asks) })
}

/// The editor in the page's own colours.
fn look(theme: &ChromeTheme) -> Look {
    let of = |it| -> Hsla { color(it) };
    let palette = [
        theme.card,
        of(status::FAILED),
        theme.green_text,
        theme.orange_text,
        theme.accent,
        theme.accent,
        theme.text2,
        theme.text,
    ];
    let mut look = Look::of_terminal(theme.card, theme.text, palette);
    (look.font_size, look.line_height) = (11.5, 1.48);
    look
}

impl Page {
    /// What is edited, where that is the object that shows.
    pub fn edit_here(&self) -> Option<&Edit> {
        let context = &self.looks.as_ref()?.context;
        let place = &self.opened_detail()?.place;
        self.edit.as_ref().filter(|it| it.is_of(context, place))
    }

    /// The text of an object that is to be made, where it shows: in the detail's place.
    pub fn new_here(&self) -> Option<&Edit> {
        let context = &self.looks.as_ref()?.context;
        let is_here = self.shows == Shows::List && self.opened_detail().is_none();
        let edit = self.edit.as_ref().filter(|it| is_here && it.is_new())?;
        edit.is_of(context, &edit.place).then_some(edit)
    }

    /// Whether `then`, which leaves the object that is edited for `to`, waits: a person is
    /// asked first, and it is done once they let go of what they typed.
    pub fn holds(
        &mut self,
        to: Option<&Place>,
        then: impl FnOnce(&mut Self, &mut Cx<Self>) + 'static,
        cx: &mut Cx<Self>,
    ) -> bool {
        let context = self.looks.as_ref().map(|it| &it.context);
        let Some(edit) = &self.edit else { return false };
        if to.zip(context).is_some_and(|(to, context)| edit.is_of(context, to)) {
            return false;
        }
        if !edit.is_changed {
            self.edit = None;
            return false;
        }
        let asks = Confirmation {
            title: format!("Discard {}?", edit.is_lost()).into(),
            scope: Some(edit.context.name.clone().into()),
            lines: vec![LOST.into()],
            button: "Discard".into(),
            refusal: Some("Keep Editing".into()),
            is_destructive: true,
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| {
                if yes {
                    it.edit = None;
                    window.focus(&it.focus, cx);
                    then(it, cx);
                    cx.notify();
                }
            });
        };
        self.in_window(
            |it, window, cx| {
                let _ = it.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
            },
            cx,
        );
        true
    }

    /// Done once what goes on now is over, for that may have the window.
    pub fn in_window(
        &self,
        does: impl FnOnce(&mut Self, &mut Window, &mut Cx<Self>) + 'static,
        cx: &mut Cx<Self>,
    ) {
        let (own, page) = (self.own, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = page.update(cx, |it, cx| does(it, window, cx));
            });
        });
    }

    /// `y`: the object's text, to be typed in.
    pub fn edit_chosen(&mut self, cx: &mut Cx<Self>) {
        if let Some(places) = self.meant(Act::Apply, cx) {
            self.edit_these(places, cx);
        }
    }

    /// The same of `places`, of which there may be only one.
    pub fn edit_these(&mut self, mut places: Vec<Place>, cx: &mut Cx<Self>) {
        if !self.may(Act::Apply, &places, cx) {
            return;
        }
        let Some(place) = places.pop() else { return };
        let (then, to) = (place.clone(), place.clone());
        if self.holds(Some(&place), move |it, cx| it.edit_of(then, cx), cx) {
            return;
        }
        self.edit_of(to, cx);
    }

    fn edit_of(&mut self, place: Place, cx: &mut Cx<Self>) {
        self.tab = Tab::Yaml;
        self.begins = Some(place.clone());
        self.open_place(place, From::List, cx);
        self.follow_edit(cx);
    }

    /// Something came of the object that shows: the text begins, or follows it.
    pub fn follow_edit(&mut self, cx: &mut Cx<Self>) {
        let place = self.opened_detail().map(|it| &it.place);
        if self.begins.as_ref() != place {
            self.begins = None;
        }
        if self.edit_here().is_some() {
            if self.begins.take().is_some() {
                self.in_window(|it, window, cx| it.focus_edit(window, cx), cx);
            }
            return self.edit_heard(cx);
        }
        if self.begins.is_none() {
            return;
        }
        let Some(opened) = self.opened_detail() else { return };
        let begun = opened.kept.read(|it| match (it.state(), it.object()) {
            (State::There, Some(object)) => Some(Buffer::new(object)),
            _ => None,
        });
        let Some(begun) = begun else { return };
        let place = self.begins.take();
        match (begun, place) {
            (Ok(buffer), Some(place)) => {
                self.in_window(|it, window, cx| it.begin(buffer, place, window, cx), cx);
            }
            (Err(why), _) => self.say(why, cx),
            _ => {}
        }
    }

    fn begin(&mut self, buffer: Buffer, place: Place, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(context) = self.looks.as_ref().map(|it| it.context.clone()) else { return };
        let options = Options {
            name: match &*place.name {
                "" => format!("The YAML of a new {}", place.title).into(),
                _ => format!("The YAML of {}", spoken(&place)).into(),
            },
            language: Language::named("yaml"),
            tab_width: 2,
            knower: Some(docs::knower(&self.clusters, &context)),
            ..Options::default()
        };
        let (text, look) = (buffer.base().to_owned(), look(&self.theme));
        let pane = cx.new(|cx| EditorPane::with_text(text, options, look, window, cx));
        let docs = self.clusters.read(cx).docs.clone();
        let reads = cx.observe(&docs, |this, _, cx| this.mark_edit(cx));
        let hears = cx.subscribe(&pane, |this, pane, event, cx| {
            let Some(edit) = this.edit.as_mut().filter(|it| it.pane == pane) else { return };
            if matches!(event, EditorEvent::Changed) {
                edit.changes += 1;
                edit.weigh(cx);
                this.mark_edit(cx);
                cx.notify();
            }
        });
        self.edit = Some(Edit {
            context,
            place,
            pane,
            buffer,
            is_changed: false,
            changes: 0,
            sent: String::new(),
            tried: None,
            why: None,
            scroll: UniformListScrollHandle::new(),
            explained: None,
            marks: None,
            _hears: [hears, reads],
        });
        self.mark_edit(cx);
        self.focus_edit(window, cx);
        cx.notify();
    }

    /// A new object's text, to be typed in: nothing is sent before it is tried.
    pub fn edit_new(&mut self, place: Place, text: String, window: &mut Window, cx: &mut Cx<Self>) {
        self.begin(Buffer::of_new(text), place, window, cx);
        if let Some(edit) = self.new_here() {
            window.focus(&edit.pane.focus_handle(cx), cx);
        }
    }

    fn focus_edit(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if self.tab == Tab::Yaml
            && let Some(edit) = self.edit_here()
        {
            window.focus(&edit.pane.focus_handle(cx), cx);
        }
    }

    fn edit_heard(&mut self, cx: &mut Cx<Self>) {
        let Some(opened) = self.opened_detail() else { return };
        let Some(typed) = self.edit.as_ref().map(|it| it.typed(cx)) else { return };
        let mut buffer = match &self.edit {
            Some(edit) => edit.buffer.clone(),
            None => return,
        };
        let text = opened.kept.read(|it| match (it.state(), it.object()) {
            (State::Gone, _) => {
                buffer.gone();
                None
            }
            (State::There, Some(object)) => buffer.served(object, &typed),
            _ => None,
        });
        if let Some(edit) = &mut self.edit {
            edit.buffer = buffer;
            edit.weigh(cx);
        }
        self.goes_on_with(text, cx);
    }

    /// Another text in the editor, where there is one.
    fn goes_on_with(&mut self, text: Option<String>, cx: &mut Cx<Self>) {
        let Some(text) = text else { return };
        self.in_window(
            move |it, window, cx| {
                let Some(edit) = &mut it.edit else { return };
                // It is another one by now, and is asked for again.
                if edit.buffer.base() != text {
                    return;
                }
                edit.pane.update(cx, |it, cx| it.set_text(text, window, cx));
                (edit.tried, edit.why) = (None, None);
                edit.weigh(cx);
                cx.notify();
            },
            cx,
        );
    }

    /// The banner's answers.
    pub fn keep_mine(&mut self, cx: &mut Cx<Self>) {
        let Some(edit) = &mut self.edit else { return };
        edit.buffer.keep();
        edit.tried = None;
        edit.weigh(cx);
        cx.notify();
    }

    pub fn take_theirs(&mut self, cx: &mut Cx<Self>) {
        let Some(edit) = &mut self.edit else { return };
        let text = edit.buffer.take();
        self.goes_on_with(Some(text), cx);
    }

    pub fn stop_editing(&mut self, cx: &mut Cx<Self>) {
        if !self.holds(None, |_, _| (), cx) {
            let focus = self.focus.clone();
            self.in_window(move |_, window, cx| window.focus(&focus, cx), cx);
        }
        cx.notify();
    }

    /// Has the server say what would become of the object, and shows that; with `asks`, the
    /// person is asked then whether it is to be done.
    pub fn try_edit(&mut self, asks: bool, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(edit) = self.edit_here().or_else(|| self.new_here()) else { return };
        let (place, typed) = (edit.place.clone(), edit.typed(cx));
        let why = match &edit.buffer.now {
            _ if edit.buffer.awaits() => Some("What was applied is being read again."),
            Now::Same if typed == edit.buffer.base() && !edit.is_new() => Some(NOTHING),
            Now::Same => None,
            Now::Moved(_) => Some(FIRST),
            Now::Replaced => Some("Another object has its name by now: these edits aren't its."),
            Now::Gone => Some("The object isn't there any more: nothing to apply."),
        };
        if let Some(why) = why {
            return self.say(why, cx);
        }
        let edited = Edited {
            typed: typed.clone(),
            base: edit.buffer.base().to_owned(),
            uid: edit.buffer.uid().to_owned(),
        };
        if !self.may(Act::Apply, std::slice::from_ref(&place), cx) {
            return;
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return };
        let Some(served) = self.served(&place) else { return };
        let (tries, what) = if place.name.is_empty() {
            let namespace = place.namespace.as_deref().unwrap_or_default();
            let tries = ways.tries_new(&looks.context, served, namespace, edited.typed);
            (tries.boxed(), format!("the new {}", place.title))
        } else {
            let tries = ways.tries(&looks.context, served, &place, edited);
            (tries.boxed(), format!("the edits to {}", spoken(&place)))
        };
        let tries = cx.background_executor().spawn(tries);
        self.say(format!("Trying {what}: nothing is changed by it…"), cx);
        if let Some(edit) = &mut self.edit {
            (edit.sent, edit.tried, edit.why) = (typed, None, None);
        }
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let tried = tries.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                this.was_tried(tried, asks, window, cx);
            });
        }));
    }

    fn was_tried(
        &mut self,
        tried: Result<Tried, Untried>,
        asks: bool,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        cx.notify();
        let has_moved = matches!(tried, Err(Untried::Moved));
        let is_here = self.edit_here().or_else(|| self.new_here()).is_some();
        let Some(edit) = self.edit.as_mut().filter(|_| is_here) else { return };
        if edit.typed(cx) != edit.sent {
            return self.say("The text changed while it was tried: try it again.", cx);
        }
        match tried {
            Ok(tried) => {
                let shown = Difference::new(&tried);
                let is_none = shown.is_none();
                edit.tried = Some(shown);
                edit.scroll = UniformListScrollHandle::new();
                if asks && !is_none {
                    let asked = Several { asked: vec![tried.asked], gone: Vec::new() };
                    self.asks_about(asked, window, cx);
                }
            }
            Err(Untried::Why(why) | Untried::NoPlace(why)) => edit.why = Some(why),
            Err(Untried::Moved) => edit.why = Some(MOVED.into()),
        }
        if has_moved && let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| it.refresh());
        }
    }

    /// The cluster took what was sent.
    pub fn was_applied(&mut self, place: &Place, cx: &mut Cx<Self>) {
        if self.edit.as_ref().is_some_and(Edit::is_new) {
            return self.was_made(place, cx);
        }
        let Some(edit) = self.edit.as_mut().filter(|it| it.place == *place) else { return };
        let typed = edit.typed(cx);
        let text = edit.buffer.applied(&edit.sent, &typed);
        (edit.tried, edit.why) = (None, None);
        edit.weigh(cx);
        self.goes_on_with(text, cx);
    }

    /// The new object is there: its text goes, and it is shown itself.
    fn was_made(&mut self, place: &Place, cx: &mut Cx<Self>) {
        let is_here = self.new_here().is_some();
        let Some(edit) = self.edit.as_mut().filter(|it| it.place.kind == place.kind) else {
            return;
        };
        if edit.typed(cx) != edit.sent {
            (edit.tried, edit.why) = (None, Some(MADE.into()));
            return cx.notify();
        }
        self.edit = None;
        if is_here && self.is_shown {
            self.open_place(place.clone(), From::List, cx);
            let focus = self.focus.clone();
            self.in_window(move |_, window, cx| window.focus(&focus, cx), cx);
        }
    }

    // How it looks.

    pub fn color_edit(&self, cx: &mut Cx<Self>) {
        if let Some(edit) = &self.edit {
            let look = look(&self.theme);
            edit.pane.update(cx, |it, cx| it.set_look(look, cx));
        }
    }

    pub fn edit_drawn(&self, edit: &Edit, cx: &mut Cx<Self>) -> AnyElement {
        let theme = self.theme;
        let button = |label: &'static str, is_main: bool| {
            push(label, is_main, &theme).debug_selector(move || label.into())
        };
        let says = match &edit.tried {
            Some(it) if it.is_none() => "The server would change nothing".to_owned(),
            Some(it) => format!("{} · not applied yet", it.summed()),
            None if edit.is_new() => "In memory only · nothing is made yet".to_owned(),
            None => "In memory only · secrets masked".to_owned(),
        };
        let says = div().flex_1().min_w_0().truncate().child(says);
        let turns = match edit.tried {
            Some(_) => {
                button("Back to the Text", false).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(edit) = &mut this.edit {
                        edit.tried = None;
                    }
                    this.focus_edit(window, cx);
                    if let Some(edit) = this.new_here() {
                        window.focus(&edit.pane.focus_handle(cx), cx);
                    }
                    cx.notify();
                }))
            }
            None => button("Diff", false)
                .on_click(cx.listener(|this, _, window, cx| this.try_edit(false, window, cx))),
        };
        let applies = button("Apply…", edit.is_changed || edit.is_new())
            .on_click(cx.listener(|this, _, window, cx| this.try_edit(true, window, cx)));
        let stops = button("Stop Editing", false)
            .on_click(cx.listener(|this, _, _, cx| this.stop_editing(cx)));
        let aside = (!self.has_text_apart && !edit.is_new()).then(|| {
            button("Beside the Terminal", false)
                .on_click(cx.listener(|this, _, _, cx| this.turn_text(true, cx)))
        });
        let row = bar(&theme).child(says).children(aside).child(turns).child(applies).child(stops);
        let body = match &edit.tried {
            Some(tried) => difference(tried, &edit.scroll, &theme),
            None => div().size_full().child(edit.pane.clone()).into_any_element(),
        };
        let above = || div().flex_none().px(px(12.0)).py(px(6.0)).text_size(px(11.5));
        let tells = edit.tried.iter().flat_map(|it| &it.tells).cloned().map(SharedString::from);
        let tells: Vec<_> = tells.map(|it| div().child(it)).collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .capture_action(cx.listener(|this, _: &Save, window, cx| {
                cx.stop_propagation();
                this.try_edit(true, window, cx);
            }))
            .child(row)
            .children(self.banner(edit, cx))
            .children(edit.why.clone().map(|why| above().child(wrong(why))))
            .when(!tells.is_empty(), |it| {
                it.child(above().text_color(theme.orange_text).children(tells))
            })
            .child(div().flex_1().min_h_0().child(body))
            .children(edit.tried.is_none().then(|| self.explained_drawn(edit, cx)))
            .into_any_element()
    }

    /// What became of the object under the edits.
    fn banner(&self, edit: &Edit, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let words = match &edit.buffer.now {
            Now::Same => return None,
            // It may be what is being applied just now.
            Now::Moved(_) if self.changing.is_some() => return None,
            Now::Moved(_) => UNDER,
            Now::Replaced => {
                "Another object has its name now. The edits are of the one before, and can't be \
                 applied to this one."
            }
            Now::Gone => "The object is gone from the cluster. The text is still here.",
        };
        let choices = matches!(edit.buffer.now, Now::Moved(_)).then(|| {
            let theirs = push("Take the Server's", false, theme)
                .debug_selector(|| "take theirs".into())
                .on_click(cx.listener(|this, _, _, cx| this.take_theirs(cx)));
            let mine = push("Keep Mine", false, theme)
                .debug_selector(|| "keep mine".into())
                .on_click(cx.listener(|this, _, _, cx| this.keep_mine(cx)));
            [theirs, mine]
        });
        let row = div().flex_none().flex().items_center().gap(px(8.0)).px(px(12.0)).py(px(6.0));
        let row = row.text_size(px(11.5)).text_color(theme.text);
        let row = row.bg(color(status::WAITING).opacity(0.16));
        let row = row.child(div().flex_1().min_w_0().child(words));
        Some(row.children(choices.into_iter().flatten()).into_any_element())
    }
}

fn difference(
    shown: &Difference,
    scroll: &UniformListScrollHandle,
    theme: &ChromeTheme,
) -> AnyElement {
    if shown.is_none() {
        let why = "By what the server says, the object would be as it is.";
        return alone(why, theme).into_any_element();
    }
    let (lines, theme) = (shown.lines.clone(), *theme);
    let draw = move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
        range.map(|at| history::line(&lines[at], &theme)).collect::<Vec<_>>()
    };
    uniform_list("the difference", shown.lines.len(), draw)
        .with_width_from_item(Some(shown.widest))
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(scroll)
        .size_full()
        .into_any_element()
}
