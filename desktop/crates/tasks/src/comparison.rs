//! The agents that were given one task, beside each other: how far each is, what it
//! changed and cost, and the one that is kept. Nothing goes by keeping one; the others are
//! wound down here, each step asked about.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, FontWeight,
    IntoElement, KeyDownEvent, Render, ScrollHandle, SharedString, Task, Window, div, prelude::*,
    px,
};
use jiff::Timestamp;
use overterm_layout::TabId;
use overterm_tasks::Task as Begun;
use overterm_tasks::board::Column;
use overterm_tasks::compare::{Tried, duration, keeping, stem, tried};
use overterm_window::{
    About, ChromeTheme, Front, Icon, Panel, Stands, button, go_to_tab, panel_header, plain, push,
    tip,
};

use crate::board::hash;
use crate::known::{Does, Known, Measured, Viewer};

/// How often what each changed is read again.
const EVERY: Duration = Duration::from_secs(15);

pub static COMPARISON: About = About {
    id: "comparison",
    name: "Compare Agents",
    icon: Icon::SPLIT_RIGHT,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

pub struct Comparison(pub(crate) Entity<Siblings>);

impl Comparison {
    pub fn new(known: Entity<Known>, cx: &mut App) -> Self {
        Self(cx.new(|cx| {
            cx.observe(&known, |this: &mut Siblings, _, cx| this.settle(cx)).detach();
            Siblings {
                known,
                theme: ChromeTheme::default(),
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                of: None,
                measured: HashMap::new(),
                is_shown: false,
                measuring: None,
                is_reading: false,
            }
        }))
    }
}

impl Panel for Comparison {
    fn about(&self) -> &'static About {
        &COMPARISON
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        let known = self.0.read(cx).known.clone();
        self.0.update(cx, |it, cx| {
            it.is_shown = shown;
            (it.of, it.measuring) = (None, None);
            cx.notify();
        });
        known.update(cx, |it, cx| it.set_shown(Viewer::Comparison, shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        let known = self.0.read(cx).known.clone();
        known.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

pub(crate) struct Siblings {
    known: Entity<Known>,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Which one is measured, and those of it.
    of: Option<(String, Vec<PathBuf>)>,
    measured: HashMap<PathBuf, Measured>,
    is_shown: bool,
    measuring: Option<Task<()>>,
    /// What each cost is read now.
    is_reading: bool,
}

impl Siblings {
    /// Another comparison, or another number of them: measured anew.
    fn settle(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !self.is_shown {
            return;
        }
        let known = self.known.read(cx);
        let of = known.compared().map(|id| {
            let there = self.tasks_of(&id, known).into_iter().map(|it| it.worktree).collect();
            (id, there)
        });
        if of != self.of {
            if of.as_ref().map(|it| &it.0) != self.of.as_ref().map(|it| &it.0) {
                self.measured.clear();
            }
            self.of = of;
            self.measure(cx);
        }
    }

    /// Those whose worktree is there.
    fn tasks_of(&self, id: &str, known: &Known) -> Vec<Begun> {
        let rows = known.rows();
        let all = tried(id, &rows).into_iter().filter(|it| it.column != Column::Archived);
        all.map(|it| it.task.clone()).collect()
    }

    /// With what each cost once, and what it changed for as long as this is on screen.
    fn measure(&mut self, cx: &mut Context<Self>) {
        self.is_reading = self.of.is_some();
        self.measuring = self.of.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                let mut costs = true;
                loop {
                    let asked = this.update(cx, |this, cx| {
                        let known = this.known.read(cx);
                        let id = this.of.as_ref().map(|it| it.0.clone()).unwrap_or_default();
                        let (tasks, source) = (this.tasks_of(&id, known), known.source.clone());
                        source.measure(tasks, costs, cx)
                    });
                    let Ok(asked) = asked else { return };
                    let read = asked.await;
                    let taken = this.update(cx, |this, cx| {
                        for (worktree, new) in read {
                            let old = this.measured.entry(worktree).or_default();
                            *old = Measured { cost: new.cost.or(old.cost), ..new };
                        }
                        this.is_reading = false;
                        cx.notify();
                    });
                    if taken.is_err() {
                        return;
                    }
                    costs = false;
                    cx.background_executor().timer(EVERY).await;
                }
            })
        });
        cx.notify();
    }

    fn does(&self, what: Does, window: &mut Window, cx: &mut Context<Self>) {
        self.known.clone().update(cx, |it, cx| it.asks(what, window, cx));
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.known.read(cx).workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(COMPARISON.id, window, cx));
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            self.close(window, cx);
            cx.stop_propagation();
        }
    }

    fn header(&self, title: Option<String>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let again = self.of.is_some().then(|| {
            let says = "Read the changes and costs again";
            button("read again", Icon::REFRESH, px(20.0), says, theme)
                .on_click(cx.listener(|this, _, _, cx| this.measure(cx)))
        });
        let close = button("close the comparison", Icon::CLOSE, px(20.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let title =
            title.map_or_else(|| COMPARISON.name.to_owned(), |it| format!("Try with… “{it}”"));
        panel_header(title.clone(), title, theme).children(again).child(close)
    }

    /// One of its verbs. `named` is the branch: there is one of each on every card.
    fn verb(
        &self,
        words: impl Into<SharedString>,
        named: &str,
        what: Does,
        cx: &Context<Self>,
    ) -> AnyElement {
        let words: SharedString = words.into();
        let id = format!("{words} {named}");
        let selector = id.clone();
        push(words, false, &self.theme)
            .id(id)
            .debug_selector(move || selector.clone())
            .on_click(cx.listener(move |this, _, window, cx| this.does(what.clone(), window, cx)))
            .into_any_element()
    }

    fn card(
        &self,
        it: &Tried<'_>,
        tab: Option<TabId>,
        (kept, is_away): (Option<&str>, bool),
        keeping: Option<(String, String)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (theme, task) = (&self.theme, it.task);
        let small = || div().text_size(px(11.0)).text_color(theme.text2);
        let name = task.agent.map_or("Shell", |it| it.name());
        let (state, tone) = match (task.is_kept, it.column) {
            (true, _) => ("Kept", theme.green_text),
            (_, Column::NeedsYou) => (it.state(), theme.orange_text),
            _ => (it.state(), theme.text2),
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(
                small()
                    .flex_1()
                    .min_w_0()
                    .font(plain())
                    .text_ellipsis_middle()
                    .child(task.branch.clone()),
            )
            .child(small().flex_none().text_color(tone).child(state));
        let took = duration(it.took(Timestamp::now()));
        let folder = task.worktree.clone();
        let mut lines = vec![small().child(format!("{took} · {}", it.changes()))];
        lines.push(small().text_color(theme.text3).child(it.cost()));
        let mut verbs = Vec::new();
        let is_archived = it.column == Column::Archived;
        if is_away {
            let words = "Its folder can’t be reached: its disk may not be connected.";
            lines.push(small().text_color(theme.orange_text).child(words));
        }
        if is_archived {
            let restores = Does::Restore(Box::new(task.clone()));
            verbs.push(self.verb("Restore", &task.branch, restores, cx));
        } else if kept.is_some() && !task.is_kept {
            lines.push(small().child(it.wind_down()));
            let closes =
                |words: String| self.verb(words, &task.branch, Does::CloseTabs(folder.clone()), cx);
            verbs.push(match it.tabs {
                0 => self.verb("Remove Worktree…", &task.branch, Does::Remove(folder.clone()), cx),
                1 => closes("Close Tab…".to_owned()),
                many => closes(format!("Close {many} Tabs…")),
            });
        } else {
            match tab {
                Some(tab) => {
                    let id = format!("Go to Tab {}", task.branch);
                    let selector = id.clone();
                    let goes = push("Go to Tab", false, theme)
                        .id(id)
                        .debug_selector(move || selector.clone())
                        .on_click(move |_, _, cx| cx.defer(move |cx| go_to_tab(tab, cx)));
                    verbs.push(goes.into_any_element());
                }
                None => {
                    let again = if task.agent.is_some() { "Open Again" } else { "Open" };
                    verbs.push(self.verb(again, &task.branch, Does::Open(folder.clone()), cx));
                }
            }
            if let (None, Some((title, detail))) = (kept, keeping) {
                let keeps = Does::Keep { worktree: folder, title, detail };
                let keeps = self.verb("Keep This One…", &task.branch, keeps, cx);
                let says = "The others are then offered for removal, each asked about";
                let keeps = div().id(("keeps", task.created.as_nanosecond() as u64)).child(keeps);
                verbs.push(keeps.tooltip(tip(says, theme)).into_any_element());
            }
        }
        let selector = format!("sibling {}", task.branch);
        div()
            .id(("a sibling", hash(&task.worktree)))
            .debug_selector(move || selector.clone())
            .role(Role::ListItem)
            .aria_label(format!("{name}, {}, {state}", task.branch))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(5.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.border)
            .when(task.is_kept, |it| it.bg(theme.row_selected))
            .child(head)
            .children(lines)
            .child(div().flex().flex_wrap().gap(px(6.0)).pt(px(3.0)).children(verbs))
            .into_any_element()
    }

    /// What was typed for all of them.
    fn title(&self, all: &[Tried<'_>]) -> Option<String> {
        let first = all.first()?.task;
        Some(stem(&first.branch, first.agent).to_owned())
    }

    pub(crate) fn measured_of(&self, worktree: &Path) -> Measured {
        self.measured.get(worktree).copied().unwrap_or_default()
    }
}

impl Render for Siblings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let known = self.known.read(cx);
        let rows = known.rows();
        let mut all = known.compared().map(|id| tried(&id, &rows)).unwrap_or_default();
        for it in &mut all {
            let Measured { changed, cost, uncommitted } = self.measured_of(&it.task.worktree);
            (it.changed, it.cost, it.uncommitted) = (changed, cost, uncommitted);
        }
        let kept = all.iter().find(|it| it.task.is_kept).map(|it| it.task.branch.as_str());
        let cards: Vec<_> = all
            .iter()
            .map(|it| {
                let is_it = |row: &&overterm_tasks::board::Row<'_, TabId>| {
                    row.task.is_some_and(|task| task.is(it.task))
                };
                let tab = rows.iter().find(is_it).and_then(|it| it.tab.copied());
                let is_away = known.is_away(&it.task.worktree);
                let keeping = keeping(&it.task.worktree, &all);
                self.card(it, tab, (kept, is_away), keeping, cx)
            })
            .collect();
        let title = self.title(&all);
        let empty = cards.is_empty().then(|| {
            div().p(px(12.0)).text_color(theme.text3).child(
                "New Task’s Try with several agents gives one task to two or three of them; they \
                 are compared here.",
            )
        });
        div()
            .id("the comparison")
            .debug_selector(|| "the comparison".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(self.header(title, cx))
            .children(empty)
            .child(
                div()
                    .id("the siblings")
                    .role(Role::List)
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(10.0))
                    .p(px(12.0))
                    .overflow_y_scroll()
                    .children(cards),
            )
    }
}
