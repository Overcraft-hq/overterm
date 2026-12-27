//! The card under a tab the pointer rests on: each of its panes with what runs
//! there, where, on which branch, how it is and for how long. The pointer goes
//! through it, and any press or key takes it away.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    App, BoxShadow, Context, Div, FontWeight, IntoElement, SharedString, Task, anchored, black,
    deferred, div, point, prelude::*, px,
};
use overterm_layout::{Kind, Mark, PaneId, Tab, TabId, Tile, pane_state};

use crate::icons::{Icon, icon};
use crate::strip::Strip;
use crate::tile;
use crate::workspace::Workspace;

/// How long the pointer rests before there is a card,
const RESTS: Duration = Duration::from_millis(600);
/// and before the next tab's, while one is there or was just now.
const NEXT: Duration = Duration::from_millis(100);
const JUST_NOW: Duration = Duration::from_millis(300);

pub(crate) struct Hover {
    tab: TabId,
    is_shown: bool,
    /// Of its panes' folders, as they are told while the card is there: a
    /// branch heard before may be another by now.
    pub branches: BTreeMap<PathBuf, String>,
    /// First the wait, then who is asked of the branches.
    _work: Vec<Task<()>>,
}

impl Strip {
    pub(crate) fn hovered(&mut self, tab: TabId, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            if self.hover.as_ref().is_some_and(|it| it.tab == tab) {
                self.unhover(cx);
            }
            return;
        }
        self.unhover(cx);
        let now = cx.background_executor().now();
        let soon = self.hid.is_some_and(|it| now.saturating_duration_since(it) < JUST_NOW);
        let wait = cx.background_executor().timer(if soon { NEXT } else { RESTS });
        let coming = cx.spawn(async move |this, cx| {
            wait.await;
            let _ = this.update(cx, |this, cx| this.show_card(cx));
        });
        let branches = BTreeMap::new();
        self.hover = Some(Hover { tab, is_shown: false, branches, _work: vec![coming] });
    }

    /// Something is done, or the pointer is elsewhere.
    pub(crate) fn unhover(&mut self, cx: &mut Context<Self>) {
        if self.hover.take().is_some_and(|it| it.is_shown) {
            self.hid = Some(cx.background_executor().now());
            cx.notify();
        }
    }

    pub(crate) fn show_card(&mut self, cx: &mut Context<Self>) {
        let Some(hover) = &mut self.hover else { return };
        let Some(workspace) = self.workspace.upgrade() else { return };
        let it = workspace.read(cx);
        let panes = it.tabs.get(hover.tab).map(|it| it.panes.leaves()).unwrap_or_default();
        let folders = panes.iter().filter_map(|id| it.panes.get(id)?.directory.clone());
        let folders: std::collections::BTreeSet<PathBuf> = folders.collect();
        let asked = folders.into_iter().map(|folder| {
            let (tell, told) = mpsc::unbounded();
            (it.host.tell_checkout(folder.clone(), tell, cx), folder, told)
        });
        let asked: Vec<_> = asked.collect();
        let hears = asked.into_iter().map(|(telling, folder, mut told)| {
            cx.spawn(async move |this, cx| {
                let _telling = telling;
                while let Some(checkout) = told.next().await {
                    let heard = this.update(cx, |this, cx| {
                        let Some(hover) = &mut this.hover else { return };
                        match checkout.and_then(|it| it.branch) {
                            Some(branch) => hover.branches.insert(folder.clone(), branch),
                            None => hover.branches.remove(&folder),
                        };
                        cx.notify();
                    });
                    if heard.is_err() {
                        return;
                    }
                }
            })
        });
        hover._work = hears.collect();
        hover.is_shown = true;
        cx.notify();
    }

    pub(crate) fn card_shown(&self, it: &Workspace, cx: &App) -> Option<HoverCard> {
        let hover = self.hover.as_ref().filter(|it| it.is_shown)?;
        let now = cx.background_executor().now();
        Some(HoverCard::of(it.tabs.get(hover.tab)?, &hover.branches, it, now, cx))
    }

    pub(crate) fn hover_card(&self, it: &Workspace, cx: &App) -> Option<impl IntoElement + use<>> {
        let card = self.card_shown(it, cx)?;
        let place = self.places.get(self.hover.as_ref()?.tab)?;
        let under = point(place.left(), place.bottom() + px(6.0));
        let card =
            anchored().position(under).snap_to_window_with_margin(px(8.0)).child(card.draw(it));
        Some(deferred(card).with_priority(2))
    }
}

/// What a card says.
#[derive(Debug, PartialEq)]
pub(crate) struct HoverCard {
    pub title: String,
    /// All of what it asks, while it waits.
    pub question: Option<String>,
    pub panes: Vec<HoverPane>,
    pub notes: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct HoverPane {
    tile: Tile,
    pub name: String,
    pub folder: Option<String>,
    pub branch: Option<String>,
    pub state: String,
    waits: bool,
    /// What the app says of it, on one line.
    pub says: Option<String>,
}

impl HoverCard {
    pub fn of(
        tab: &Tab,
        branches: &BTreeMap<PathBuf, String>,
        it: &Workspace,
        now: Instant,
        cx: &App,
    ) -> Self {
        let panes = tab.panes.leaves();
        // The one its mark is of, else the one its agent works in.
        let has_agent = |id: &PaneId| it.panes.get(id).is_some_and(|it| it.agent().is_some());
        let works = panes.iter().copied().find(has_agent);
        let about = works.filter(|_| !tab.activity.needs_attention()).unwrap_or(tab.told_by());
        let pane = |id: PaneId| {
            let pane = it.panes.get(&id)?;
            let activity = (id == about).then_some(&tab.activity);
            Some(HoverPane {
                tile: pane.tile().unwrap_or(Kind::Shell.into()),
                name: pane.name.clone().unwrap_or_else(|| pane.runs_words(cx)),
                folder: pane.directory.as_deref().map(|folder| it.tilde(folder)),
                branch: pane.directory.as_ref().and_then(|it| branches.get(it).cloned()),
                state: match pane.item() {
                    Some(item) if item.is_unsaved(cx) => "Unsaved".into(),
                    Some(_) => String::new(),
                    None => pane_state(activity, pane.runs_since(), now),
                },
                waits: activity.is_some_and(|it| it.mark() == Mark::Waiting),
                says: pane.terminal().and_then(|pane| {
                    let says = it.host.says_of(pane, cx).card?;
                    Some(says.split_whitespace().collect::<Vec<_>>().join(" "))
                }),
            })
        };
        // What more there is to an end than that it is one.
        let ended = matches!(tab.activity.mark(), Mark::Failed | Mark::Done);
        let note = tab.activity.note().filter(|it| ended && *it != tab.activity.words());
        let note = note.map(ToOwned::to_owned);
        let muted = tab.muted.then(|| "Muted: nobody is told of it".to_owned());
        let suspended = it.is_suspended(tab).then(|| "Suspended: right-click to resume".to_owned());
        Self {
            title: tab.title().to_owned(),
            question: tab.activity.asked(240),
            panes: panes.into_iter().filter_map(pane).collect(),
            notes: note.into_iter().chain(suspended).chain(muted).collect(),
        }
    }

    fn draw(self, it: &Workspace) -> Div {
        let theme = it.theme;
        let shadow = BoxShadow::new(px(0.), px(6.), black().opacity(0.28)).blur_radius(px(18.));
        let small = || div().text_size(px(11.0)).text_color(theme.text2);
        let row = |pane: HoverPane| {
            let state = if pane.waits { theme.orange_text } else { theme.text2 };
            let first = div()
                .flex()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().truncate().child(pane.name))
                .child(div().flex_none().text_color(state).child(pane.state));
            let folder = pane.folder.map(|folder| {
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_middle()
                    .child(folder)
            });
            let branch = pane.branch.map(|branch| {
                let name = div().min_w_0().overflow_hidden().whitespace_nowrap();
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon(Icon::BRANCH, px(10.0), theme.text3))
                    .child(name.text_ellipsis_middle().child(branch))
            });
            let says = pane.says.map(|it| small().truncate().child(it));
            let has_place = folder.is_some() || branch.is_some();
            let place = small().flex().gap(px(8.0)).children(folder).children(branch);
            div().flex().gap(px(8.0)).child(tile::tiles(&[pane.tile], None, true, &theme)).child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(first)
                    .when(has_place, |it| it.child(place))
                    .children(says),
            )
        };
        let question = self.question.map(|asked| {
            div().text_color(theme.orange_text).line_clamp(4).text_ellipsis().child(asked)
        });
        let title: SharedString = self.title.into();
        let title =
            div().font_weight(FontWeight::SEMIBOLD).line_clamp(2).text_ellipsis().child(title);
        let notes =
            self.notes.into_iter().map(|it| small().line_clamp(3).text_ellipsis().child(it));
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w(px(320.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(theme.tab)
            .border_1()
            .border_color(theme.text3.opacity(0.4))
            .shadow(vec![shadow])
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(title)
            .children(question)
            .children(self.panes.into_iter().map(row))
            .children(notes)
    }
}
