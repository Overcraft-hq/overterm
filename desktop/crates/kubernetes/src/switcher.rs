//! The contexts, the namespaces, the kinds and the rows of the one that shows, over any tab:
//! to go to one by a few letters of its name, or to open a terminal in a context.
//!
//! While it lies there the cluster is looked at as by the page: the kubeconfigs are read,
//! and the kind that the page is on is followed. Nothing else of the page is asked for, and
//! nothing once it is gone.

use gpui::accesskit::Role;
use gpui::{
    Context as Cx, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, WeakEntity,
    Window, deferred, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::scope::Scope;
use overterm_search::fuzzy_score;
use overterm_window::{
    ChromeTheme, Row, RowKind, Workspace, color, over_card, over_field, over_ground, over_keys,
    status,
};

use crate::page::{Page, Shows};
use crate::panel::KUBERNETES;
use crate::picker::{Choice, Picker};

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(420.0);
const ROW: Pixels = px(30.0);
/// Whoever wants what is further down types a letter more.
const MOST: usize = 200;
/// So many go to the list of everything, which ranks all it has at each letter.
const PLACES: usize = 2_000;

const MAC: bool = cfg!(target_os = "macos");

/// Where an entry leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    Context(String),
    Terminal(String),
    Namespaces(Scope),
    /// By its full name.
    Kind(String),
    Row(String, RowId),
}

#[derive(Clone, Debug)]
struct Entry {
    to: To,
    title: String,
    about: String,
    /// Other names it is found by, as `:` knows them.
    also: Vec<String>,
    is_production: bool,
}

impl Entry {
    fn score(&self, typed: &str) -> Option<i64> {
        let names = std::iter::once(&self.title).chain(&self.also);
        names.filter_map(|name| fuzzy_score(typed, name)).max()
    }
}

pub struct Switcher {
    page: Entity<Page>,
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    field: Entity<Field>,
    /// Only the terminals.
    pub only_terminals: bool,
    found: Vec<Entry>,
    /// Which of those found the keys are at.
    at: usize,
    scroll: ScrollHandle,
    _hearing: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Switcher {
    pub fn new(
        page: Entity<Page>,
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        only_terminals: bool,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) -> Self {
        let hint = match only_terminals {
            true => "A context, for a terminal in it",
            false => "A context, a namespace, a kind or an object",
        };
        let field = cx.new(|cx| Field::new(hint, cx));
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        field.update(cx, |it, _| it.colors = colors);
        let hearing = [
            cx.observe(&page, |this, _, cx| this.look(cx)),
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.at = 0;
                    this.scroll.scroll_to_item(0);
                    this.find(cx);
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                // Heard before the field is.
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            }),
        ];
        let mut this = Self {
            page,
            workspace,
            theme,
            field,
            only_terminals,
            found: Vec::new(),
            at: 0,
            scroll: ScrollHandle::new(),
            _hearing: hearing,
        };
        this.find(cx);
        this
    }

    /// The page heard something. The entry that the keys are at stays that.
    fn look(&mut self, cx: &mut Cx<Self>) {
        let before = self.found.get(self.at).map(|it| it.to.clone());
        self.find(cx);
        let same = self.found.iter().position(|it| Some(&it.to) == before.as_ref());
        self.at = same.unwrap_or(self.at.min(self.found.len().saturating_sub(1)));
    }

    fn find(&mut self, cx: &mut Cx<Self>) {
        let typed = self.field.read(cx).text().trim().to_owned();
        let entries = self.page.read(cx).entries(self.only_terminals, cx);
        self.found = if typed.is_empty() {
            entries
        } else {
            let mut found: Vec<_> =
                entries.into_iter().filter_map(|it| Some((it.score(&typed)?, it))).collect();
            // Of two that fit as well the first stays first.
            found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            found.into_iter().map(|(_, it)| it).collect()
        };
        self.found.truncate(MOST);
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Cx<Self>) {
        let last = self.found.len().saturating_sub(1);
        self.at = self.at.saturating_add_signed(by).min(last);
        self.scroll.scroll_to_item(self.at);
        cx.notify();
    }

    /// Before the field, whose arrows would walk in what is typed.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        // An input method has its own list to walk.
        if self.field.read(cx).is_composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "enter" => self.go(window, cx),
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                self.at = 0;
                self.find(cx);
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn go(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(to) = self.found.get(self.at).map(|it| it.to.clone()) else { return };
        cx.emit(DismissEvent);
        match to {
            To::Terminal(context) => {
                let page = self.page.clone();
                // The window is asked, which is putting this away.
                window.defer(cx, move |window, cx| {
                    page.update(cx, |it, cx| it.ask_for_terminal(&context, window, cx));
                });
            }
            to => on_page(window, cx, move |page, _, cx| page.go(to, cx)),
        }
    }

    #[cfg(test)]
    pub fn lines(&self) -> Vec<String> {
        let sign = |at| if at == self.at { "> " } else { "" };
        let all = self.found.iter().enumerate();
        all.map(|(at, it)| format!("{}{} — {}", sign(at), it.title, it.about)).collect()
    }

    // Drawing.

    fn row(&self, at: usize, entry: &Entry, cx: &Cx<Self>) -> Stateful<gpui::Div> {
        let (theme, is_it) = (self.theme, at == self.at);
        let ink = if entry.is_production { color(status::FAILED) } else { theme.text3 };
        let about = div().flex_1().min_w_0().truncate().text_size(px(11.0)).text_color(ink);
        div()
            .id(("entry", at))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}", entry.title, entry.about))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().flex_none().max_w(px(320.0)).truncate().child(entry.title.clone()))
            .child(about.child(entry.about.clone()))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.at = at;
                this.go(window, cx);
            }))
    }

    fn keys(&self) -> Vec<(&'static str, SharedString)> {
        let [enter, escape] = if MAC { ["↩", "esc"] } else { ["Enter", "Esc"] };
        let does = self.found.get(self.at).map(|it| match it.to {
            To::Terminal(_) => "Open a terminal",
            _ => "Show in Kubernetes",
        });
        does.map(|it| (enter, it.into())).into_iter().chain([(escape, "Close".into())]).collect()
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Cx<Self>) -> impl IntoElement {
        let theme = self.theme;
        let nothing = self.found.is_empty().then(|| {
            let typed = self.field.read(cx).text().trim();
            let words = match self.page.read(cx).says_nothing(cx) {
                Some(words) => words,
                None => format!("Nothing here is called “{typed}”"),
            };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let cx: &Cx<Self> = cx;
        let rows: Vec<_> =
            self.found.iter().enumerate().map(|(at, it)| self.row(at, it, cx)).collect();
        let list = div()
            .id("entries")
            .role(Role::ListBox)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let says =
            if self.only_terminals { "Terminal in a Context" } else { "Kubernetes Switcher" };
        let card = over_card(says, (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(list)
            .child(over_keys(self.keys(), &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}

/// Opens the page, if it isn't there, and does this on it, once the window is done with
/// what it is at.
pub fn on_page(
    window: &mut Window,
    cx: &mut gpui::App,
    does: impl FnOnce(&mut Page, &mut Window, &mut Cx<Page>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(KUBERNETES.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<Page>().ok()) {
            page.update(cx, |page, cx| does(page, window, cx));
        }
    });
}

impl Page {
    /// Lays the switcher over the window, whatever is in front there; its key again puts it
    /// away.
    pub fn switch(&mut self, only_terminals: bool, window: &mut Window, cx: &mut Cx<Self>) {
        if !self.clusters.read(cx).options().is_on {
            // It says there how to have it.
            return on_page(window, cx, |_, _, _| {});
        }
        let (page, theme) = (cx.entity(), self.theme);
        let _ = self.window.clone().update(cx, |_, cx| {
            cx.defer_in(window, move |workspace, window, cx| {
                let before = workspace.laid_over();
                let before = before.and_then(|it| it.clone().downcast::<Switcher>().ok());
                if before.is_some_and(|it| it.read(cx).only_terminals == only_terminals) {
                    return workspace.end_over(window, cx);
                }
                page.update(cx, |it, cx| it.hold(true, cx));
                let (of, own) = (page.clone(), cx.weak_entity());
                let view = cx.new(|cx| Switcher::new(of, own, theme, only_terminals, window, cx));
                // After what was picked has opened the page: it follows on, and doesn't
                // begin anew.
                cx.observe_release(&view, move |_, _, cx| {
                    let page = page.clone();
                    cx.defer(move |cx| page.update(cx, |it, cx| it.hold(false, cx)));
                })
                .detach();
                workspace.lay_over(&view, window, cx);
            });
        });
    }

    fn go(&mut self, to: To, cx: &mut Cx<Self>) {
        match to {
            To::Context(name) => self.pick_context(&name, cx),
            To::Namespaces(scope) => self.show_namespaces(scope, cx),
            To::Kind(kind) => self.show_kind(&kind, cx),
            To::Row(kind, id) => {
                self.show_kind(&kind, cx);
                let place = {
                    use overterm_resource_list::Lists as _;
                    self.place(&id)
                };
                self.listing.chosen.one(id);
                if let Some(at) = place {
                    self.listing.show(at);
                }
                cx.notify();
            }
            To::Terminal(_) => {}
        }
    }

    /// Why there is nothing at all to pick, where that is so.
    pub fn says_nothing(&self, cx: &gpui::App) -> Option<String> {
        let clusters = self.clusters.read(cx);
        if !clusters.is_read {
            return Some(clusters.failed.clone().unwrap_or_else(|| "Reading…".to_owned()));
        }
        clusters.contexts.is_empty().then(|| "No kubeconfig names a context.".to_owned())
    }

    fn entries(&self, only_terminals: bool, cx: &gpui::App) -> Vec<Entry> {
        let clusters = self.clusters.read(cx);
        let looks = self.looks.as_ref();
        let shown = looks.map(|it| &*it.context.name);
        let contexts = Picker::contexts(&clusters.contexts, shown).results();
        let contexts = contexts.into_iter().filter_map(|it| match it.choice {
            Choice::Context(name) => Some((name, it.title, it.detail, it.is_production)),
            _ => None,
        });
        let contexts: Vec<_> = contexts.collect();
        let terminals = contexts.iter().map(|(name, title, detail, is_production)| {
            let asks = if *is_production { " · asked first" } else { "" };
            Entry {
                to: To::Terminal(name.clone()),
                title: format!("Terminal in {title}"),
                about: format!("{detail}{asks} · your current context stays as it is"),
                also: vec![name.clone()],
                is_production: *is_production,
            }
        });
        if only_terminals {
            return terminals.collect();
        }
        let mut entries: Vec<_> = contexts
            .iter()
            .map(|(name, title, detail, is_production)| {
                let showing = if shown == Some(&**name) { " · showing" } else { "" };
                Entry {
                    to: To::Context(name.clone()),
                    title: title.clone(),
                    about: format!("Context · {detail}{showing}"),
                    also: vec![name.clone()],
                    is_production: *is_production,
                }
            })
            .collect();
        let Some(looks) = looks else {
            entries.extend(terminals);
            return entries;
        };
        let title = looks.context.title();
        let namespaces = self.picks_namespaces(None).map(|it| it.results()).unwrap_or_default();
        entries.extend(namespaces.into_iter().filter_map(|it| {
            let Choice::Scope(scope) = it.choice else { return None };
            let showing = if scope == looks.scope { " · showing" } else { "" };
            Some(Entry {
                to: To::Namespaces(scope),
                title: it.title,
                about: format!("Namespace in {title}{showing}"),
                also: Vec::new(),
                is_production: false,
            })
        }));
        entries.extend(self.rows_of(title));
        for section in crate::catalog::Section::ALL {
            entries.extend(looks.catalog.of(section).map(|it| {
                let served = &it.served;
                let first = served.short.first().unwrap_or(&served.kind.resource);
                let names = [&served.name, &served.singular, &served.kind.resource];
                let names: Vec<_> = names.into_iter().chain(&served.short).cloned().collect();
                Entry {
                    to: To::Kind(it.kind().to_string()),
                    title: format!("Go to {}", it.title),
                    about: format!("Kind · {} · {}", section.title(), format_args!(":{first}")),
                    also: names,
                    is_production: false,
                }
            }));
        }
        entries.extend(terminals);
        entries
    }

    /// The same places for the list of everything, while the page shows: elsewhere they would
    /// be in the way of a person's own. Its terminals are left to the switcher.
    pub fn places_at_hand(&self, cx: &gpui::App) -> Vec<Row> {
        if !self.is_shown {
            return Vec::new();
        }
        let entries = self.entries(false, cx).into_iter();
        let entries = entries.filter(|it| !matches!(it.to, To::Terminal(_)));
        let row = |it: Entry| {
            let to = it.to.clone();
            let does = move |window: &mut Window, cx: &mut gpui::App| {
                let to = to.clone();
                on_page(window, cx, move |page, _, cx| page.go(to, cx));
            };
            let id = format!("kubernetes.go.{:?}", it.to);
            let asks = if it.is_production { " · production" } else { "" };
            Row::new(RowKind::Cluster, id, it.title, does).detail(format!("{}{asks}", it.about))
        };
        entries.take(PLACES).map(row).collect()
    }

    /// The rows of the kind that the page is on, as its filter lets them through.
    fn rows_of(&self, context: &str) -> Vec<Entry> {
        let Some(offered) = self.offered().filter(|_| self.shows == Shows::List) else {
            return Vec::new();
        };
        let kind = &*offered.served.name;
        let rows = (0..self.view.len()).filter_map(|at| {
            self.row(at, |row, _| {
                let id = row.id().to_owned();
                let (status, namespace) = (row.status(), id.as_ref().namespace.unwrap_or(""));
                let words = [kind, &*status, namespace, context];
                let words: Vec<_> = words.into_iter().filter(|it| !it.is_empty()).collect();
                Entry {
                    title: id.as_ref().name.to_owned(),
                    about: words.join(" · "),
                    to: To::Row(self.kind.clone(), id),
                    also: Vec::new(),
                    is_production: false,
                }
            })
        });
        rows.collect()
    }
}
