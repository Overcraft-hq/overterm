//! The reasons drawn: a file's under its head, and By Reason's cards.

use gpui::accesskit::Role;
use gpui::{Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use jiff::Timestamp;
use overterm_git::reasons::Group;
use overterm_window::{Icon, icon, plain, push, tip};

use crate::pane::ChangesPane;
use crate::view::HIGH;
use crate::why;

impl ChangesPane {
    /// One of a file's reasons: the agent's words, and when. A press shows every one, or
    /// the newest again.
    pub(crate) fn why_row(
        &self,
        at: usize,
        index: usize,
        path: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.theme;
        let reasons = self.why.of(path);
        let Some(edit) = reasons.get(index) else { return div().id(("why", at * 64 + index)) };
        let hidden = match (index, self.why_open.contains(path)) {
            (0, false) => reasons.len() - 1,
            _ => 0,
        };
        let when = why::ago(edit.at, Timestamp::now());
        let more = (hidden > 0).then(|| format!("+{hidden}"));
        let said = [more, when].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let owned = path.to_owned();
        let selector = format!("why {path} {index}");
        let text = edit.reason.text.lines().next().unwrap_or_default().to_owned();
        div()
            .id(("why", at * 64 + index))
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(SharedString::from(edit.reason.text.clone()))
            .h(px(HIGH))
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(24.0))
            .pr(px(6.0))
            .cursor_pointer()
            .tooltip(tip(format!("{}\n\n{}", why::said_by(edit), edit.reason.text), &theme))
            .child(icon(Icon::SPEECH, px(10.0), theme.text3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(theme.text2)
                    .child(text),
            )
            .child(div().flex_none().text_size(px(10.0)).text_color(theme.text3).child(said))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_why(&owned, cx);
            }))
    }

    /// By Reason: the changes not staged, a card per reason an agent gave making them — its
    /// words, when, its hunks by file and lines — with Stage and Commit Alone…; what no edit
    /// covers last, to stage by hand. None while it isn't on.
    pub(crate) fn reason_list(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.by_reason || self.shown_scope() != crate::scope::Scope::Uncommitted {
            return None;
        }
        let theme = self.theme;
        let note = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let mut list = div()
            .id("the reasons")
            .debug_selector(|| "the reasons".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(8.0));
        let staged = match &self.read {
            Some(Ok(read)) => read.files.iter().filter(|it| it.staged).count(),
            _ => 0,
        };
        if staged > 0 {
            list = list.child(note(format!(
                "{staged} staged already: Commit Alone puts them back with the unstaged changes \
                 first, kept."
            )));
        }
        let Some(groups) = self.groups() else {
            return Some(list.child(note("Reading…".into())));
        };
        if groups.is_empty() {
            list = list.child(note("Nothing left unstaged.".into()));
        } else if groups.iter().all(|it| it.reason.is_none()) {
            list = list.child(note("No agent session’s edits cover these changes.".into()));
        }
        for (at, group) in groups.iter().enumerate() {
            list = list.child(self.reason_card(at, group, cx));
        }
        Some(
            list.child(note(
                "Hunks go to the newest edit whose lines they touch — approximate once lines are \
             edited again."
                    .into(),
            )),
        )
    }

    fn reason_card(&self, at: usize, group: &Group, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let words = group.reason.as_ref().map_or("No reason found", |it| it.text.as_str());
        let says = match &group.reason {
            Some(reason) => format!(
                "What {} said making them:\n\n{}",
                why::agent_title(&reason.agent),
                reason.text
            ),
            None => "Changes no edit of an agent session covers".into(),
        };
        let when = group
            .time
            .and_then(|it| Timestamp::from_millisecond((it * 1000.0) as i64).ok())
            .and_then(|it| why::ago(Some(it), Timestamp::now()));
        let head =
            div()
                .flex()
                .items_start()
                .gap(px(6.0))
                .child(icon(Icon::SPEECH, px(10.0), theme.text3))
                .child(
                    div()
                        .id(("reason", at))
                        .debug_selector(move || format!("reason {at}"))
                        .flex_1()
                        .min_w_0()
                        .line_clamp(3)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if group.reason.is_some() { theme.text } else { theme.text3 })
                        .tooltip(tip(says, &theme))
                        .child(words.to_owned()),
                )
                .children(when.map(|it| {
                    div().flex_none().text_size(px(11.0)).text_color(theme.text3).child(it)
                }));
        let items = group.items.iter().enumerate().map(|(index, item)| {
            let path = item.path.clone();
            div()
                .id(("item", at * 10_000 + index))
                .pl(px(16.0))
                .font(plain())
                .text_size(px(11.0))
                .text_color(theme.text3)
                .truncate()
                .cursor_pointer()
                .hover(move |it| it.text_color(theme.text))
                .tooltip(tip(format!("Show {}’s diff", item.path), &theme))
                .child(item.label())
                .on_click(cx.listener(move |this, _, _, cx| this.reveal(&path, cx)))
        });
        let busy = self.doing.is_some();
        let id = group.id();
        let stage = push("Stage", false, &theme)
            .debug_selector(move || format!("stage reason {at}"))
            .tooltip(tip("These changes into the index; the files stay as they are", &theme))
            .when(busy, |it| it.opacity(0.5))
            .on_click(cx.listener({
                let id = id.clone();
                move |this, _, _, cx| {
                    if this.doing.is_none() {
                        this.stage_reason(&id, cx);
                    }
                }
            }));
        let alone = group.reason.is_some().then(|| {
            push("Commit Alone…", false, &theme)
                .debug_selector(move || format!("commit reason {at}"))
                .tooltip(tip(
                    "Only these changes staged, the composer opened with a message from the reason",
                    &theme,
                ))
                .when(busy, |it| it.opacity(0.5))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.doing.is_none() {
                        this.commit_alone(&id, window, cx);
                    }
                }))
        });
        let foot = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div().flex_1().text_size(px(11.0)).text_color(theme.text3).child(group.summary()),
            )
            .child(stage)
            .children(alone);
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(theme.row_selected.opacity(0.55))
            .border_1()
            .border_color(theme.menu_edge)
            .child(head)
            .children(items)
            .child(foot)
    }
}
