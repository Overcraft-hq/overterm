//! The page of one app that only Argo CD's marks tell of: how its objects are, each with
//! what is under it, and what only its Application would know, which isn't here.
//!
//! It is read once when it opens and when somebody asks for it again, never followed. An
//! object that comes for it is told to the section too, so that both say the same. A link
//! in a mark is text: nothing here opens one.

use std::sync::Arc;

use gpui::accesskit::Role as Spoken;
use gpui::{
    AnyElement, Context, Div, FontWeight, ScrollHandle, SharedString, Task, div, prelude::*, px,
};
use overterm_kube::{Kept, OpenApp};
use overterm_kube_detail::object::Link;
use overterm_kube_gitops::about::{About, PODS, UNKNOWN};
use overterm_kube_gitops::above::no_verbs;
use overterm_kube_gitops::app::{App, AppKey, MemberKey};
use overterm_kube_gitops::command;
use overterm_kube_gitops::health::Health;
use overterm_kube_gitops::opened::Opened;
use overterm_kube_gitops::section::Of;
use overterm_kube_gitops::tree::{Id, Node, Role, Tree};
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, button, color, push, status, tip};

use super::view::{ink, sign};
use super::{Event, GitOps};

const GONE: &str = "This app is no longer read here: its marks are gone, or its Application is \
                    read now.";

/// The app whose page is open.
pub(super) struct Shown {
    key: AppKey,
    kept: Kept<OpenApp>,
    /// `None`: nobody marks it any more.
    app: Option<Arc<App>>,
    tree: Tree,
    notes: Vec<String>,
    is_reading: bool,
    /// An agent is to be told of it, once it was read.
    is_asked_about: bool,
    /// Where the keys are, while they are in its tree.
    node: Option<Id>,
    /// The object of it that was opened last.
    went: Option<Link>,
    scroll: ScrollHandle,
    _runs: Task<()>,
}

fn link(of: &MemberKey) -> Link {
    let version = format!("{}/", of.kind.group());
    Link::new(&version, of.kind.name(), of.namespace.as_deref(), &of.name)
}

fn counts(node: &Node) -> bool {
    matches!(node.id.role, Role::Member | Role::Owned)
}

fn dot(node: &Node, theme: &ChromeTheme) -> gpui::Hsla {
    let health = node.finding.as_ref().and_then(|it| it.health).filter(|_| counts(node));
    match health {
        Some(Health::Healthy) => color(status::DONE),
        Some(Health::Progressing | Health::Suspended) => color(status::WAITING),
        Some(Health::Degraded | Health::Missing) => color(status::FAILED),
        Some(Health::Unknown) | None => theme.text3.opacity(0.6),
    }
}

impl GitOps {
    pub fn open_app(&mut self, key: AppKey, cx: &mut Context<Self>) {
        if self.app.as_ref().is_some_and(|it| it.key == key) {
            return;
        }
        let Some(asks) = &self.asks else { return };
        let (kept, runs) = self.client.app(Opened::new(&asks.discovery), self.tell());
        self.app = Some(Shown {
            key,
            kept,
            app: None,
            tree: Tree::default(),
            notes: Vec::new(),
            is_reading: true,
            is_asked_about: false,
            node: None,
            went: None,
            scroll: ScrollHandle::new(),
            _runs: cx.background_executor().spawn(runs),
        });
        self.read_app();
        cx.notify();
    }

    /// Whether there was one.
    pub fn close_app(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.app.take().is_some();
        if was_open {
            cx.notify();
        }
        was_open
    }

    #[cfg(test)]
    pub fn has_app(&self) -> bool {
        self.app.is_some()
    }

    /// An object of the open app is shown over its page.
    pub fn went(&mut self, to: &Link) {
        if let Some(shown) = &mut self.app {
            shown.went = Some(to.clone());
        }
    }

    pub fn has_gone_to(&self) -> Option<&Link> {
        self.app.as_ref()?.went.as_ref()
    }

    /// What came for its page is the section's too.
    pub(super) fn tell_of_app(&self) {
        let (Some(asks), Some(shown)) = (&self.asks, &self.app) else { return };
        let came = shown.kept.read(OpenApp::came);
        if !came.is_empty() {
            asks.marked.with(|it, _| {
                for (object, at) in came {
                    it.reads.read(object, at);
                }
            });
        }
    }

    /// Its page as the marks are now.
    pub(super) fn read_app(&mut self) {
        let (Some(asks), Some(shown)) = (&self.asks, &mut self.app) else { return };
        shown.app = self.held.apps.get(&shown.key).cloned();
        // One whose Application is read is that Application's.
        let is_a_row = self.made.place(&Of::App(shown.key.clone())).is_some();
        let Some(app) = shown.app.clone().filter(|_| is_a_row) else {
            shown.app = None;
            shown.kept.with(|it, _| it.opened.hide());
            return;
        };
        if self.is_shown {
            asks.marked.read(|marked| {
                let fresh = &marked.reads;
                shown.kept.with(|it, now| it.opened.show(&app, |key| fresh.fresh(key, now), now));
            });
        }
        shown.kept.read(|it| {
            shown.tree = Tree::of(&app, it.opened.children());
            shown.notes = it.opened.notes(&app);
            shown.is_reading = it.opened.is_reading();
        });
        if let Some(node) = &shown.node
            && !shown.tree.walk().iter().any(|(_, it)| it.id == *node)
        {
            shown.node = None;
        }
    }

    pub(super) fn look_at_app(&self, is_shown: bool) {
        // Shown again it is read with what was made anew.
        if let Some(shown) = self.app.as_ref().filter(|_| !is_shown) {
            shown.kept.with(|it, _| it.opened.hide());
        }
    }

    /// An agent is told of the app that is open, once all of it was read.
    pub fn ask_app(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.app {
            shown.is_asked_about = true;
            self.tell_agent(cx);
        }
    }

    pub(super) fn tell_agent(&mut self, cx: &mut Context<Self>) {
        let place = self.agents_place.clone();
        let Some(shown) = self.app.as_mut().filter(|it| it.is_asked_about) else { return };
        let (Some(app), Some(marks)) = (&shown.app, &self.made.marks) else { return };
        let about = About { app, marks, context: &self.context };
        let now = shown.kept.now().clock;
        if let Some(brief) = shown.kept.read(|it| it.opened.brief(&about, &place, now)) {
            shown.is_asked_about = false;
            cx.emit(Event::Ask(brief));
        }
    }

    pub fn read_app_again(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.app else { return };
        if let Some(app) = &shown.app {
            shown.kept.with(|it, now| it.opened.refresh(app, now));
            shown.is_reading = true;
            cx.notify();
        }
    }

    /// What the page does with a key while it shows this app. Whether it was one of its.
    pub fn app_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(shown) = &mut self.app else { return false };
        let is_in = shown.node.is_some();
        let by = match key {
            "tab" if is_in => {
                shown.node = None;
                cx.notify();
                return true;
            }
            "tab" => 0,
            "down" if is_in => 1,
            "up" if is_in => -1,
            "enter" if is_in => {
                if let Some(node) = &shown.node {
                    let link = link(&node.object);
                    cx.emit(Event::Link(link));
                }
                return true;
            }
            _ => return false,
        };
        shown.node = shown.tree.step(shown.node.as_ref(), by).cloned();
        let at = shown.tree.walk().iter().position(|(_, it)| Some(&it.id) == shown.node.as_ref());
        if let Some(at) = at {
            shown.scroll.scroll_to_item(NODES + at);
        }
        cx.notify();
        true
    }

    /// Its page, for the place where an object's own would be.
    pub fn app_drawn(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.app.as_ref()?;
        let theme = &self.theme;
        let row = self.made.place(&Of::App(shown.key.clone())).and_then(|at| self.made.row(at));
        let (Some(app), Some(marks), Some(row)) = (&shown.app, &self.made.marks, row) else {
            let is_reading = self.made.is_reading || self.made.marks.is_none();
            let words = if is_reading { "Reading the marks on its objects…" } else { GONE };
            let close = push("Close", false, theme).on_click(cx.listener(|this, _, _, cx| {
                this.close_app(cx);
            }));
            let words = div().text_center().text_color(theme.text2).child(words);
            let page = div().debug_selector(|| "app gone".into()).size_full().flex().flex_col();
            let page = page.items_center().justify_center().gap(px(10.0)).p(px(24.0));
            return Some(page.child(words).child(close).into_any_element());
        };
        let about = About { app, marks, context: &self.context };
        let is_probable = overterm_kube_gitops::owner::Mark::AppInstance == app.mark;

        let title = |words: &'static str| {
            let title = div().pt(px(12.0)).pb(px(3.0)).text_size(px(11.0));
            title.font_weight(FontWeight::SEMIBOLD).text_color(theme.text3).child(words)
        };
        let line = |words: String| {
            let line = div().py(px(1.0)).text_size(px(11.5)).text_color(theme.text2);
            line.child(words).into_any_element()
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        // Its objects come first, by their places: the keys go along them.
        let is_spread = app.is_spread();
        let head = div().flex().items_center().justify_between();
        let keys = match shown.node {
            None => "Tab: its objects from the keyboard",
            Some(_) => "↑ ↓ along them · ↩ opens one · Tab: back to the list",
        };
        let keys = div().text_size(px(10.5)).text_color(theme.text3).child(keys);
        let what = if shown.is_reading { "Its objects, being read…" } else { "Its objects" };
        lines.push(head.child(title(what)).child(keys).into_any_element());
        let nodes = shown.tree.walk();
        let hooks = nodes.iter().position(|(_, it)| it.id.role == Role::Hook);
        let has_pods = nodes.iter().any(|(_, it)| it.id.object.kind.name() == "Pod");
        for (at, (depth, node)) in nodes.iter().enumerate() {
            let drawn = self.node(*depth, node, is_spread, cx);
            let over = (hooks == Some(at)).then(|| title("Hooks — apart, as in Argo CD"));
            let more = node.more.clone().map(|it| {
                let left = px(16.0 * (*depth as f32 + 1.0) + 14.0);
                div().pl(left).text_size(px(11.0)).text_color(theme.text3).child(it)
            });
            lines.push(div().children(over).child(drawn).children(more).into_any_element());
        }
        if has_pods {
            lines.push(line(PODS.into()));
        }
        lines.push(title(about.unknown()).into_any_element());
        for field in UNKNOWN {
            let name = div().flex_none().w(px(170.0)).text_color(theme.text2).child(field);
            let place = div().flex_1().min_w_0().text_color(theme.text3).child(about.place());
            let row = div().flex().gap(px(8.0)).py(px(1.0)).text_size(px(11.5));
            lines.push(row.child(name).child(place).into_any_element());
        }
        lines.push(title("Whose it is").into_any_element());
        lines.extend(about.facts().into_iter().map(line));
        let hints = about.hints();
        if !hints.is_empty() {
            lines.push(title("What its marks hint at").into_any_element());
            lines.extend(hints.into_iter().map(line));
            lines.push(line("A link is text here: copy it, it is never opened.".into()));
        }
        lines.push(title("Images").into_any_element());
        let images = about.images().into_iter().chain(about.commits());
        lines.extend(images.chain([about.manifests()]).map(line));
        if !shown.notes.is_empty() {
            lines.push(title("Not all of it was read").into_any_element());
            lines.extend(shown.notes.iter().cloned().map(line));
        }

        let small = |it: Div| it.px(px(12.0)).pb(px(6.0)).text_size(px(11.5));
        let note = |words: String| small(div()).text_color(theme.text2).child(words);
        let state = div().flex().gap(px(5.0)).font_weight(FontWeight::MEDIUM);
        let state = state.text_color(ink(row.state, theme)).child(sign(row.state));
        let state = state.child(row.word.clone());
        let why = div().flex_1().min_w_0().line_clamp(2).child(row.why.clone());
        let hover = self.made.hovers.get(&row.of).cloned().unwrap_or_default();
        let state = small(div()).id("app state").flex().gap(px(8.0)).child(state).child(why);
        let page = div()
            .id("app")
            .debug_selector(|| "app".into())
            .size_full()
            .flex()
            .flex_col()
            .child(self.app_header(&about, cx))
            .child(state.tooltip(tip(hover, theme)))
            .children(about.lead().map(note))
            .child(note(no_verbs(marks, &self.context, is_probable)))
            .children(about.rollouts().map(note))
            .child(
                div()
                    .id("app parts")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&shown.scroll)
                    .px(px(12.0))
                    .pb(px(12.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .children(lines),
            );
        Some(page.into_any_element())
    }

    fn app_header(&self, about: &About, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let again = "Read again: its objects in this cluster, once. This isn't Argo CD's Refresh";
        let again = button("app again", Icon::REFRESH, px(22.0), again, theme)
            .on_click(cx.listener(|this, _, _, cx| this.read_app_again(cx)));
        let close = button("close app", Icon::CLOSE, px(22.0), "Close  Esc", theme)
            .debug_selector(|| "close app".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_app(cx);
            }));
        let label = div().flex_1().text_size(px(11.0)).font_weight(FontWeight::MEDIUM);
        let label = label.text_color(theme.text3).child(about.label());
        let name = about.app.key.app.name.clone();
        let copies = |label: &'static str, help: SharedString, text: String| {
            let push = push(label, false, theme).h(px(22.0)).text_size(px(11.0));
            push.tooltip(tip(help, theme)).on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(Event::Copy(text.clone(), "Copied."));
            }))
        };
        let command = command::of(&Of::App(about.app.key.clone()), &self.context).map(|it| {
            let help = format!("{it} — against your Argo CD server; copied, never run  k");
            copies("Copy as argocd", help.into(), it)
        });
        let buttons = div().flex().flex_wrap().gap(px(4.0));
        let ask = push("Ask Why…", false, theme).h(px(22.0)).text_size(px(11.0));
        let ask = ask.debug_selector(|| "ask why".into());
        let ask = ask.on_click(cx.listener(|this, _, _, cx| this.ask_app(cx)));
        let names = "Each of its objects, one a line".into();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(12.0))
            .child(div().flex().items_center().gap(px(4.0)).child(label).child(again).child(close))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(name.clone()),
            )
            .child(
                buttons
                    .child(ask)
                    .children(command)
                    .child(copies("Copy Name", "Its name alone".into(), name))
                    .child(copies("Copy Names", names, about.names())),
            )
    }

    fn node(
        &self,
        depth: usize,
        node: &Node,
        is_spread: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let is_here = self.app.as_ref().is_some_and(|it| it.node.as_ref() == Some(&node.id));
        let object = &node.id.object;
        let name = match &object.namespace {
            Some(namespace) if is_spread => format!("{namespace}/{}", object.name),
            _ => object.name.clone(),
        };
        // All of it is one sentence, and the name stands by itself.
        let said = node.said(is_spread);
        let rest = said.split_once(" — ").map(|it| it.1.to_owned()).unwrap_or_default();
        let is_bad = counts(node)
            && node.finding.as_ref().is_some_and(|it| it.health == Some(Health::Degraded));
        let rest_ink = if is_bad { color(status::FAILED) } else { theme.text2 };
        let id = format!("node {:?} {} {name}", node.id.role, object.kind.name());
        let selector = format!("node {} {}", object.kind.name(), object.name);
        let name_ink = if counts(node) { theme.accent_text } else { theme.text3 };
        let (to, menu) = (link(object), object.clone());
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector)
            .role(Spoken::Button)
            .aria_selected(is_here)
            .aria_label(said)
            .flex()
            .items_start()
            .gap(px(6.0))
            .pl(px(4.0 + 16.0 * depth as f32))
            .py(px(2.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .text_size(px(11.5))
            .when(is_here, |it| it.bg(theme.row_selected))
            .hover(|it| it.bg(theme.row_hovered))
            .child(div().flex_none().mt(px(4.0)).size(px(7.0)).rounded_full().bg(dot(node, theme)))
            .child(div().flex_none().text_color(theme.text3).child(object.kind.name().to_owned()))
            .child(div().flex_none().max_w(px(260.0)).truncate().text_color(name_ink).child(name))
            .child(div().flex_1().min_w_0().line_clamp(3).text_color(rest_ink).child(rest))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Link(to.clone()))))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    let entries = this.node_menu(&menu, cx);
                    this.menu_at(entries, event.position, window, cx);
                }),
            )
            .into_any_element()
    }

    fn node_menu(&self, object: &MemberKey, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let item = |label: &'static str, event: Event| {
            let this = this.clone();
            Entry::from(MenuItem::new(label, move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(event.clone()));
            }))
        };
        let name = Event::Copy(object.name.clone(), "Copied.");
        let whole = Event::Copy(object.said(true), "Copied.");
        let open = item("Open", Event::Link(link(object)));
        vec![open, Entry::Line, item("Copy Name", name), item("Copy Kind and Name", whole)]
    }

    #[cfg(test)]
    pub fn app_lines(&self) -> Vec<String> {
        let Some(shown) = &self.app else { return Vec::new() };
        let all = shown.tree.walk().into_iter();
        all.map(|(depth, it)| format!("{}{}", "  ".repeat(depth), it.said(false))).collect()
    }
}

/// What is drawn before its objects.
const NODES: usize = 1;
