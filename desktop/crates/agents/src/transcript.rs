//! One conversation read back at the right of the window, its end first: what was asked,
//! what the agent said, and a line for each tool. Read only, when it is opened and when the
//! person asks for it again; nothing of it is kept once nobody looks.

use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    ListAlignment, ListState, MouseButton, MouseDownEvent, Render, Task, WeakEntity, Window, div,
    list, prelude::*, px,
};
use overterm_agents::card::flat;
use overterm_agents::conversations::Listed;
use overterm_usage::doing::{Page, Turn, Who};
use overterm_window::{
    About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, Workspace, button,
    panel_header, plain, push,
};

use crate::cards::Stops;
use crate::earlier_view::{ring, since, title};
use crate::reader;
use crate::sessions::{Lists, name_of};

pub static SESSION: About = About {
    id: "session",
    name: "Session",
    icon: Icon::SPEECH,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

/// So much is drawn beyond what is seen.
const BEYOND: gpui::Pixels = px(400.0);

/// The view as a window has it.
pub struct Session(pub(crate) Entity<Transcript>);

impl Panel for Session {
    fn about(&self) -> &'static About {
        &SESSION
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

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

pub(crate) struct Transcript {
    workspace: WeakEntity<Workspace>,
    lists: Rc<dyn Lists>,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ListState,
    is_shown: bool,
    /// Which one, and where it was started, as the list has it.
    pub of: Option<(Listed, String)>,
    pub turns: Vec<Turn>,
    /// There is more above.
    pub earlier: Option<u64>,
    /// Why it isn't there.
    pub why: Option<String>,
    /// While it is read.
    reading: Option<(Task<()>, Stops)>,
}

impl Transcript {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        lists: Rc<dyn Lists>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace,
            lists,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ListState::new(0, ListAlignment::Bottom, BEYOND),
            is_shown: false,
            of: None,
            turns: Vec::new(),
            earlier: None,
            why: None,
            reading: None,
        }
    }

    pub fn open(&mut self, it: Listed, place: String, cx: &mut Context<Self>) {
        let is_same = self.of.as_ref().is_some_and(|of| name_of(&of.0) == name_of(&it));
        self.of = Some((it, place));
        // The one that is there stays where the person has scrolled to.
        if !is_same || self.turns.is_empty() {
            self.forget();
            self.read(None, cx);
        }
        cx.notify();
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        self.forget();
        self.read(None, cx);
        cx.notify();
    }

    fn forget(&mut self) {
        (self.reading, self.why, self.earlier) = (None, None, None);
        self.turns = Vec::new();
        self.scroll.reset(0);
    }

    /// Its end, or what stands before a place in it.
    fn read(&mut self, before: Option<u64>, cx: &mut Context<Self>) {
        let of = self.of.as_ref().filter(|_| self.is_shown);
        let Some((it, _)) = of.cloned() else { return };
        let stops = Stops::default();
        let stop = stops.0.clone();
        let read = cx.background_executor().spawn(async move {
            let stop: &AtomicBool = &stop;
            reader::read(&it, before, stop)
        });
        let task = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                match read {
                    Ok(Some(page)) => this.take(page, before.is_some()),
                    Ok(None) => {}
                    Err(why) => this.why = Some(why),
                }
                cx.notify();
            });
        });
        self.reading = Some((task, stops));
        cx.notify();
    }

    fn take(&mut self, page: Page, is_above: bool) {
        self.why = None;
        self.earlier = page.earlier;
        if is_above {
            // What is on screen stays where it is.
            self.scroll.splice(0..0, page.turns.len());
            self.turns.splice(0..0, page.turns);
        } else {
            self.scroll.reset(page.turns.len());
            self.turns = page.turns;
        }
    }

    // What the person does.

    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        self.read(None, cx);
    }

    pub fn show_earlier(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_none() && self.earlier.is_some() {
            self.read(self.earlier, cx);
        }
    }

    fn goes_on(&self, in_new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((it, _)) = self.of.clone() else { return };
        let lists = self.lists.clone();
        window.defer(cx, move |window, cx| lists.goes_on(it, in_new_tab, window, cx));
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(SESSION.id, window, cx));
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        let page = self.scroll.viewport_bounds().size.height * 0.9;
        match event.keystroke.key.as_str() {
            "up" => self.scroll.scroll_by(px(-40.0)),
            "down" => self.scroll.scroll_by(px(40.0)),
            "pageup" => self.scroll.scroll_by(-page),
            "pagedown" => self.scroll.scroll_by(page),
            "home" => self.scroll.scroll_to(gpui::ListOffset::default()),
            "end" => self.scroll.scroll_to_end(),
            "enter" => self.goes_on(modifiers.shift, window, cx),
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn menu(&self, at: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
        let Some(text) = self.turns.get(at).map(|it| it.text.clone()) else { return };
        let (workspace, position) = (self.workspace.clone(), event.position);
        let copies = workspace.clone();
        let copy = MenuItem::new("Copy", move |_, cx| {
            let _ = copies.update(cx, |it, cx| it.copy(text.clone(), cx));
        });
        window.defer(cx, move |window, cx| {
            let entries: Vec<Entry> = vec![copy.into()];
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, position, window, cx));
        });
    }

    // Drawing.

    fn turn(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some((turn, (of, _))) = self.turns.get(at).zip(self.of.as_ref()) else {
            return div().into_any_element();
        };
        let whose = |name: &'static str| {
            let name = div().text_size(px(10.5)).text_color(theme.text2).child(name);
            name.font_weight(FontWeight::SEMIBOLD)
        };
        // A line of its own for each that it had.
        let text = || {
            let lines = turn.text.split('\n').map(|line| match line.is_empty() {
                true => div().h(px(8.0)),
                false => div().child(line.to_owned()),
            });
            div().flex().flex_col().text_color(theme.text).children(lines)
        };
        let asked = |name| {
            let text = text().p(px(8.0)).mt(px(3.0)).rounded(px(6.0)).bg(theme.row_selected);
            div().child(whose(name)).child(text)
        };
        let drawn = match turn.who {
            Who::Person => asked("You"),
            Who::Another => asked("Another agent"),
            Who::Agent => div().child(whose(of.agent.name())).child(text().mt(px(3.0))),
            Who::Tool => div()
                .font(plain())
                .text_size(px(11.0))
                .text_color(theme.text2)
                .truncate()
                .child(flat(&turn.text)),
        };
        div()
            .id(("turn", at))
            .debug_selector(move || format!("turn {at}"))
            .role(Role::ListItem)
            .px(px(12.0))
            .pb(px(10.0))
            .child(drawn)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event, window, cx| this.menu(at, event, window, cx)),
            )
            .into_any_element()
    }

    fn head(&self, it: &Listed, place: &str, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let goes = |name: &'static str, in_new_tab: bool| {
            push(name, !in_new_tab, theme).debug_selector(move || name.into()).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.goes_on(in_new_tab, window, cx);
                }),
            )
        };
        let earlier = self.earlier.map(|_| {
            push("Show Earlier", false, theme)
                .debug_selector(|| "show earlier".into())
                .on_click(cx.listener(|this, _, _, cx| this.show_earlier(cx)))
        });
        let name = div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.0)).line_clamp(2);
        let of = format!("{} · {place} · {}", it.agent.name(), since(it));
        let of = div().truncate().text_size(px(11.0)).text_color(theme.text2).child(of);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.0))
            .px(px(12.0))
            .pb(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .child(name.text_color(theme.text).child(title(it)))
            .child(of)
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(goes("Resume", false))
                    .child(goes("Resume in a New Tab", true))
                    .children(earlier),
            )
    }

    fn body(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let says = match (&self.of, &self.why) {
            (None, _) => "Pick a session in the Sessions panel.",
            (_, Some(why)) => why,
            _ if !self.turns.is_empty() => {
                let this = cx.weak_entity();
                let turn = move |at: usize, window: &mut Window, cx: &mut App| {
                    let turn = this.update(cx, |this, cx| this.turn(at, window, cx));
                    turn.unwrap_or_else(|_| div().into_any_element())
                };
                return list(self.scroll.clone(), turn).size_full().into_any_element();
            }
            _ if self.reading.is_some() => "Reading its log…",
            _ => "Nothing was said in it.",
        };
        let says = div().px(px(12.0)).text_color(theme.text3).child(says.to_owned());
        says.into_any_element()
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let again = self.of.is_some().then(|| {
            button("read again", Icon::REFRESH, px(20.0), "Read it again", &theme)
                .debug_selector(|| "read it again".into())
                .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)))
        });
        let close = button("close the session", Icon::CLOSE, px(20.0), "Close", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let says = "A conversation read back. Nothing here changes it.";
        let header = panel_header(SESSION.name, says, &theme).children(again).child(close);
        let head = self.of.as_ref().map(|(it, place)| self.head(it, place, cx));
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header)
            .children(head)
            .child(div().flex_1().min_h_0().pt(px(10.0)).child(self.body(cx)))
            .children(ring(&self.focus, &theme, window))
    }
}
