//! The pane drawn: the pull request's head and its verbs, its checks with a
//! failed one's log, its description, its conversation and review threads,
//! the comment box; or every repository's that ask something of the person.

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, Render,
    SharedString, Window, div, prelude::*, px,
};
use overterm_github::inbox::Reason;
use overterm_github::markdown::{self, Block};
use overterm_github::pull_request::{
    CheckState, CheckSummary, ConversationKind, Overall, ReviewThread, State,
};
use overterm_github::write::Write;
use overterm_window::{
    BranchNote, ChromeTheme, Icon, button, color, icon, panel_header, push, status, tip,
};

use crate::PULL_REQUEST;
use crate::pane::{Log, Mode, Phase, PullRequestPane};

fn check_tone(state: CheckState, theme: &ChromeTheme) -> Hsla {
    match state {
        CheckState::Success => theme.green_text,
        CheckState::Failure => color(status::FAILED),
        CheckState::Pending => theme.orange_text,
        CheckState::Skipped => theme.text3,
    }
}

fn state_tone(state: State, theme: &ChromeTheme) -> Hsla {
    match state {
        State::Open => theme.green_text,
        State::Draft => theme.text3,
        State::Merged => theme.accent_text,
        State::Closed => color(status::FAILED),
    }
}

/// "3 checks passing", "1 failing of 4"…
pub fn checks_line(summary: &CheckSummary) -> String {
    let total = summary.total();
    let many = |n: usize| if n == 1 { "1 check".to_owned() } else { format!("{n} checks") };
    match summary.overall() {
        Overall::None => "No checks".to_owned(),
        Overall::Passing => format!("{} passing", many(total)),
        Overall::Failing => format!("{} failing of {total}", summary.failed),
        Overall::Pending => format!("{} pending of {total}", summary.pending),
    }
}

impl PullRequestPane {
    fn small(&self) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text2)
    }

    fn section_title(&self, words: impl Into<SharedString>) -> Div {
        div()
            .pt(px(10.0))
            .pb(px(2.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text2)
            .child(words.into())
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let says = "The pull request of the tab's branch: its checks, its conversation";
        let again = button("read again", Icon::REFRESH, px(20.0), "Refresh", theme)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let close = button("close the pull request", Icon::CLOSE, px(20.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        panel_header(PULL_REQUEST.name, says, theme).child(again).child(close)
    }

    fn switch(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let one = |mode: Mode, words: &'static str, says: &'static str| {
            let is_on = self.mode == mode;
            div()
                .id(words)
                .debug_selector(move || format!("mode {words}"))
                .role(Role::RadioButton)
                .aria_label(words)
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .tab_index(0)
                .flex_1()
                .flex()
                .justify_center()
                .py(px(2.0))
                .rounded(px(5.0))
                .when(is_on, |it| it.bg(theme.row_selected).text_color(theme.text))
                .when(!is_on, |it| it.text_color(theme.text2))
                .hover(move |it| it.bg(theme.row_hovered))
                .tooltip(tip(says, &theme))
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
        };
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .mx(px(8.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(theme.tab)
            .text_size(px(11.0))
            .child(one(Mode::Branch, "This Branch", "The tab's branch's pull request"))
            .child(one(
                Mode::Inbox,
                "Every Repository",
                "Pull requests that ask something of you, wherever they are",
            ))
    }

    fn markdown(&self, text: &str) -> Vec<Div> {
        let theme = &self.theme;
        markdown::parse(text)
            .into_iter()
            .map(|block| match block {
                Block::Heading { text, .. } => div().font_weight(FontWeight::SEMIBOLD).child(text),
                Block::Paragraph(text) => div().child(text),
                Block::ListItem { depth, ordinal, checked, text } => {
                    let mark = match (checked, ordinal) {
                        (Some(true), _) => "☑".to_owned(),
                        (Some(false), _) => "☐".to_owned(),
                        (None, Some(n)) => format!("{n}."),
                        (None, None) => "•".to_owned(),
                    };
                    div()
                        .flex()
                        .gap(px(4.0))
                        .pl(px(depth as f32 * 12.0))
                        .child(div().flex_none().text_color(theme.text3).child(mark))
                        .child(div().flex_1().min_w_0().child(text))
                }
                Block::Code { text, .. } => self.mono(text),
                Block::Quote(text) => div()
                    .pl(px(8.0))
                    .border_l_2()
                    .border_color(theme.menu_edge)
                    .text_color(theme.text2)
                    .child(text),
                Block::Rule => div().h(px(1.0)).bg(theme.menu_edge),
                Block::Table(rows) => self.mono(rows.join("\n")),
            })
            .collect()
    }

    fn mono(&self, text: impl Into<SharedString>) -> Div {
        div()
            .px(px(6.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .bg(self.theme.term)
            .font_family("monospace")
            .text_size(px(11.0))
            .child(text.into())
    }

    fn field_box(&self) -> Div {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(self.theme.menu_edge)
            .bg(self.theme.term)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn branch_body(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let mut drawn: Vec<AnyElement> = Vec::new();
        if let Some((number, repository)) = &self.picked {
            let named = match repository {
                Some(repository) => format!("{repository} #{number}"),
                None => format!("#{number}"),
            };
            let back = push("Back to the Branch’s", false, &theme)
                .debug_selector(|| "unpick".into())
                .on_click(cx.listener(|this, _, _, cx| this.unpick(cx)));
            let line = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(self.small().flex_1().child(format!("Picked: {named}")))
                .child(back);
            drawn.push(line.into_any_element());
        } else {
            drawn.extend(self.note.as_ref().map(|it| self.note(it, cx).into_any_element()));
        }
        let words = match &self.phase {
            Phase::Idle | Phase::Loading if self.detail.is_none() => Some("Reading…".to_owned()),
            Phase::None => Some(match (&self.front, &self.branch) {
                (None, _) => "The tab in front is in no folder.".to_owned(),
                (_, Some(branch)) => format!("No pull request for {branch}."),
                (_, None) => "No branch checked out here.".to_owned(),
            }),
            Phase::Failed(said) => Some(said.clone()),
            _ => None,
        };
        if let Some(words) = words {
            let failed = matches!(self.phase, Phase::Failed(_));
            let ink = if failed { color(status::FAILED) } else { theme.text3 };
            drawn.push(
                div()
                    .debug_selector(|| "what the pane says".into())
                    .py(px(6.0))
                    .text_color(ink)
                    .child(words)
                    .into_any_element(),
            );
            if self.detail.is_none() {
                if self.phase == Phase::None && self.branch.is_some() {
                    drawn.extend(self.create_form(cx));
                }
                return drawn;
            }
        }
        let Some(detail) = &self.detail else { return drawn };
        let summary = &detail.summary;
        let title = div()
            .debug_selector(|| "the pull request's title".into())
            .text_size(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(summary.title.clone());
        let state = div()
            .flex_none()
            .px(px(5.0))
            .rounded(px(4.0))
            .text_color(state_tone(summary.state, &theme))
            .bg(state_tone(summary.state, &theme).opacity(0.14))
            .child(summary.state.name());
        let line = div().flex().items_center().gap(px(6.0)).child(state).child(
            self.small()
                .debug_selector(|| "the pull request's line".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .child(format!(
                    "#{} by {} · {} ← {}",
                    summary.number, detail.author, detail.base, summary.branch
                )),
        );
        let counts = self.small().child(format!(
            "+{} −{} · {} files · {}",
            detail.additions,
            detail.deletions,
            detail.changed_files,
            checks_line(&summary.checks)
        ));
        drawn.extend([
            title.into_any_element(),
            line.into_any_element(),
            counts.into_any_element(),
        ]);
        // The verbs.
        let number = summary.number;
        let mut verbs = div().flex().flex_wrap().gap(px(6.0)).py(px(4.0));
        verbs = verbs.child(
            push("Review", true, &theme)
                .debug_selector(|| "Review".into())
                .tooltip(tip("Its files side by side, over the tabs", &theme))
                .on_click(cx.listener(|this, _, window, cx| this.review(window, cx))),
        );
        if self.offers_task() {
            let said = match detail.cross_repository {
                true => {
                    "A fork's: a worktree at its head on a branch of its own, and an agent in it — New Task's sheet, filled"
                }
                false => "A worktree on its branch, and an agent in it — New Task's sheet, filled",
            };
            verbs = verbs.child(
                push("New Task…", false, &theme)
                    .debug_selector(|| "New Task".into())
                    .tooltip(tip(said, &theme))
                    .on_click(cx.listener(|this, _, window, cx| this.new_task(window, cx))),
            );
        }
        if let Some(url) = summary.url.clone() {
            verbs = verbs.child(
                push("Copy Link", false, &theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(url.clone(), cx))),
            );
        }
        if summary.state == State::Draft {
            verbs = verbs.child(
                push("Mark Ready…", false, &theme).debug_selector(|| "Mark Ready".into()).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.ask_write(Write::Ready { number }, window, cx)
                    }),
                ),
            );
        }
        if summary.state.is_live() {
            verbs = verbs.child(
                push("Approve…", false, &theme).debug_selector(|| "Approve".into()).on_click(
                    cx.listener(move |this, _, window, cx| {
                        let body = this.comment.read(cx).text().trim().to_owned();
                        this.ask_write(Write::Approve { number, body }, window, cx);
                    }),
                ),
            );
        }
        if summary.state == State::Open {
            verbs = verbs.child(
                push("Merge…", false, &theme)
                    .debug_selector(|| "Merge".into())
                    .on_click(cx.listener(|this, _, window, cx| this.ask_merge(window, cx))),
            );
        }
        drawn.push(verbs.into_any_element());
        // The checks.
        if !detail.checks.is_empty() {
            drawn.push(self.section_title("CHECKS").into_any_element());
            for (at, check) in detail.checks.iter().enumerate() {
                let failed = check.state == CheckState::Failure;
                let job = check.actions_job();
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(22.0))
                    .child(icon(Icon::DISC, px(8.0), check_tone(check.state, &theme)))
                    .child(div().flex_1().min_w_0().truncate().child(check.name.clone()))
                    .children(
                        check
                            .workflow
                            .clone()
                            .map(|it| self.small().text_color(theme.text3).child(it)),
                    );
                if failed {
                    let one = check.clone();
                    let shown = self.logs.contains_key(&check.name);
                    row = row.child(
                        push(if shown { "Hide Log" } else { "Log" }, false, &theme)
                            .id(("log", at))
                            .debug_selector({
                                let name = check.name.clone();
                                move || format!("log {name}")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_log(&one, cx))),
                    );
                    if let Some((run, _)) = job {
                        row = row.child(push("Re-run…", false, &theme).id(("rerun", at)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.ask_write(Write::RerunFailed { run }, window, cx);
                            }),
                        ));
                    }
                }
                drawn.push(row.into_any_element());
                match self.logs.get(&check.name) {
                    Some(Log::Loading) => {
                        drawn.push(self.small().child("Reading its log…").into_any_element())
                    }
                    Some(Log::Loaded(text)) => drawn.push(
                        self.mono(text.clone())
                            .debug_selector(|| "a check's log".into())
                            .into_any_element(),
                    ),
                    Some(Log::Failed(said)) => drawn.push(
                        self.small()
                            .text_color(color(status::FAILED))
                            .child(said.clone())
                            .into_any_element(),
                    ),
                    None => {}
                }
            }
        }
        // The description.
        if !detail.body.trim().is_empty() {
            drawn.push(self.section_title("DESCRIPTION").into_any_element());
            let blocks = div().flex().flex_col().gap(px(4.0)).children(self.markdown(&detail.body));
            drawn.push(blocks.into_any_element());
        }
        // The conversation.
        if !detail.conversation.is_empty() {
            drawn.push(self.section_title("CONVERSATION").into_any_element());
            for item in &detail.conversation {
                let verdict = match &item.kind {
                    ConversationKind::Comment => "commented".to_owned(),
                    ConversationKind::Review(state) => match state.as_str() {
                        "APPROVED" => "approved".to_owned(),
                        "CHANGES_REQUESTED" => "requested changes".to_owned(),
                        _ => "reviewed".to_owned(),
                    },
                };
                let one = div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .py(px(4.0))
                    .child(self.small().child(format!("{} {verdict}", item.author)))
                    .children(self.markdown(&item.body));
                drawn.push(one.into_any_element());
            }
        }
        // The review threads.
        if !self.threads.is_empty() {
            drawn.push(self.section_title("REVIEW THREADS").into_any_element());
            for (at, thread) in self.threads.iter().enumerate() {
                drawn.push(self.thread(at, thread, cx).into_any_element());
            }
        }
        // The comment box.
        let comment = push(if self.posting { "Posting…" } else { "Comment" }, true, &theme)
            .debug_selector(|| "Comment".into())
            .on_click(cx.listener(|this, _, _, cx| this.post_comment(cx)));
        drawn.push(self.section_title("COMMENT").into_any_element());
        drawn.push(self.field_box().child(self.comment.clone()).into_any_element());
        drawn.push(div().flex().child(div().flex_1()).child(comment).into_any_element());
        drawn
    }

    /// The branch's note: what is still to be done of it, before the pull request goes on.
    fn note(&self, note: &BranchNote, cx: &Context<Self>) -> Div {
        const MOST: usize = 8;
        let theme = self.theme;
        let says = match note.open.len() {
            0 => "Branch note: no open tasks".to_owned(),
            1 => "Branch note: 1 open task".to_owned(),
            open => format!("Branch note: {open} open tasks"),
        };
        let file = note.file.clone();
        let open = push("Open Note", false, &theme)
            .debug_selector(|| "open the branch's note".into())
            .on_click(cx.listener(move |this, _, window, cx| this.open_file(&file, window, cx)));
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(icon(Icon::NOTES, px(12.0), theme.text2))
            .child(self.small().flex_1().child(says))
            .child(open);
        let more = note.open.len().saturating_sub(MOST);
        let task = |task: &SharedString| {
            div()
                .flex()
                .gap(px(6.0))
                .child(div().flex_none().text_color(theme.text3).child("☐"))
                .child(div().flex_1().min_w_0().line_clamp(2).child(task.clone()))
        };
        div()
            .debug_selector(|| "the branch's note".into())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(4.0))
            .child(head)
            .children(note.open.iter().take(MOST).map(task))
            .children((more > 0).then(|| self.small().child(format!("and {more} more"))))
    }

    /// Create Pull Request: a button, then its form.
    fn create_form(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let Some(facts) = &self.creating else {
            let start = push("Create Pull Request…", true, &theme)
                .debug_selector(|| "Create Pull Request".into())
                .on_click(cx.listener(|this, _, _, cx| this.start_create(cx)));
            return vec![div().flex().child(start).into_any_element()];
        };
        let label = |words: &'static str| self.small().pt(px(4.0)).child(words);
        let draft = self.draft;
        let ticked = div()
            .id("draft")
            .debug_selector(|| "Draft".into())
            .role(Role::CheckBox)
            .aria_toggled(if draft { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .child(icon(if draft { Icon::CHECK } else { Icon::PLUS }, px(11.0), theme.text2))
            .child("Draft")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.draft = !draft;
                cx.notify();
            }));
        let cancel = push("Cancel", false, &theme).on_click(cx.listener(|this, _, _, cx| {
            this.creating = None;
            cx.notify();
        }));
        let create = push(if self.posting { "Opening…" } else { "Create…" }, true, &theme)
            .debug_selector(|| "Create".into())
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        let pushed = (!facts.pushed).then(|| {
            self.small()
                .text_color(theme.orange_text)
                .child("The branch isn't pushed yet: push it first, in Changes or Overgit.")
        });
        let commits = match facts.commits.len() {
            1 => "1 commit".to_owned(),
            many => format!("{many} commits"),
        };
        vec![
            self.section_title(format!("CREATE PULL REQUEST · {commits}")).into_any_element(),
            label("Title").into_any_element(),
            self.field_box().child(self.title.clone()).into_any_element(),
            label("Description").into_any_element(),
            self.field_box().child(self.body.clone()).into_any_element(),
            label("Into").into_any_element(),
            self.field_box().child(self.base.clone()).into_any_element(),
            div().children(pushed).into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .pt(px(4.0))
                .child(div().flex_1().child(ticked))
                .child(cancel)
                .child(create)
                .into_any_element(),
        ]
    }

    fn thread(&self, at: usize, thread: &ReviewThread, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let place = match thread.line {
            Some(line) => format!("{}, line {line}", thread.path),
            None => format!("{} (outdated)", thread.path),
        };
        let mut drawn = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .py(px(4.0))
            .px(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .child(self.small().font_weight(FontWeight::SEMIBOLD).child(place));
        if !thread.context.is_empty() {
            drawn = drawn.child(self.mono(thread.context.join("\n")));
        }
        for comment in &thread.comments {
            drawn = drawn
                .child(self.small().child(comment.author.clone()))
                .children(self.markdown(&comment.body));
        }
        let id = thread.id;
        if self.replying == Some(id) {
            let post = push(if self.posting { "Posting…" } else { "Reply" }, true, &theme)
                .id(("post reply", at))
                .debug_selector(|| "Post Reply".into())
                .on_click(cx.listener(|this, _, _, cx| this.post_reply(cx)));
            let cancel = push("Cancel", false, &theme).id(("cancel reply", at)).on_click(
                cx.listener(|this, _, _, cx| {
                    this.replying = None;
                    cx.notify();
                }),
            );
            drawn = drawn
                .child(self.field_box().child(self.reply.clone()))
                .child(div().flex().gap(px(6.0)).child(div().flex_1()).child(cancel).child(post));
        } else {
            drawn =
                drawn.child(
                    div().flex().child(div().flex_1()).child(
                        push("Reply", false, &theme)
                            .id(("reply", at))
                            .debug_selector(move || format!("reply {id}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_reply(id, window, cx)
                            })),
                    ),
                );
        }
        drawn
    }

    fn inbox_body(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let answer = match &self.inbox {
            None => return vec![self.small().py(px(6.0)).child("Reading…").into_any_element()],
            Some(Err(said)) => {
                return vec![
                    self.small()
                        .debug_selector(|| "what the pane says".into())
                        .py(px(6.0))
                        .text_color(color(status::FAILED))
                        .child(said.clone())
                        .into_any_element(),
                ];
            }
            Some(Ok(answer)) => answer,
        };
        if answer.rows.is_empty() {
            return vec![
                self.small().py(px(6.0)).child("Nothing asks anything of you.").into_any_element(),
            ];
        }
        let mut drawn = Vec::new();
        for reason in Reason::ALL {
            let rows: Vec<_> = answer.rows.iter().filter(|it| it.section() == reason).collect();
            if rows.is_empty() {
                continue;
            }
            let more = if answer.truncated.contains(&reason) { "+" } else { "" };
            drawn.push(
                self.section_title(format!(
                    "{} {}{more}",
                    reason.said().to_uppercase(),
                    rows.len()
                ))
                .into_any_element(),
            );
            for row in rows {
                let (number, repository) = (row.number, row.repository.clone());
                let selector = format!("inbox {}#{}", row.repository, row.number);
                let line = div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .role(Role::ListItem)
                    .flex()
                    .flex_col()
                    .py(px(3.0))
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(move |it| it.bg(theme.row_hovered))
                    .child(div().truncate().child(row.title.clone()))
                    .child(self.small().truncate().child(format!(
                        "{} #{} · {} · {}",
                        row.repository,
                        row.number,
                        row.author,
                        row.standing()
                    )))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pick(number, Some(repository.clone()), cx)
                    }));
                drawn.push(line.into_any_element());
            }
        }
        drawn
    }
}

impl Render for PullRequestPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let body = match self.mode {
            Mode::Branch => self.branch_body(cx),
            Mode::Inbox => self.inbox_body(cx),
        };
        let failed = self.post_error.clone().map(|it| {
            self.small()
                .debug_selector(|| "what failed".into())
                .px(px(12.0))
                .text_color(color(status::FAILED))
                .child(it)
        });
        div()
            .id("the pull request")
            .debug_selector(|| "the pull request".into())
            .key_context("PullRequest")
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .font_weight(FontWeight::NORMAL)
            .child(self.header(cx))
            .child(self.switch(cx))
            .children(failed)
            .child(
                div()
                    .id("the pull request's body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(12.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(body),
            )
    }
}
