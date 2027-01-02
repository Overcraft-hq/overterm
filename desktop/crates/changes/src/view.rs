//! The pane drawn, the pointer and the keys.

use std::ops::Range;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, SharedString, Stateful, Window, div, prelude::*, px, uniform_list,
};
use overterm_git::diff::{Kind, Line};
use overterm_git::status::{self, ChangedFile};
use overterm_window::{
    ChromeTheme, Icon, button, color, icon, panel_header, plain, push, status as tones, tip,
};

use crate::CHANGES;
use crate::card::{Action, Card};
use crate::pane::ChangesPane;
use crate::rows::Row;
use crate::scope::{Scope, totals};

/// Every row is this high: only those in sight are drawn.
pub const HIGH: f32 = 22.0;

fn tone(kind: status::Kind, theme: &ChromeTheme) -> Hsla {
    match kind {
        status::Kind::Added | status::Kind::Untracked => theme.green_text,
        status::Kind::Deleted | status::Kind::Conflicted => color(tones::FAILED),
        _ => theme.orange_text,
    }
}

/// `before → after`, or the path.
fn name(file: &ChangedFile) -> String {
    match &file.original {
        Some(before) => format!("{before} → {}", file.path),
        None => file.path.clone(),
    }
}

/// `3 files  +12 −4`
pub fn counts(files: &[ChangedFile]) -> String {
    let (added, removed) = totals(files);
    let files = if files.len() == 1 { "1 file".into() } else { format!("{} files", files.len()) };
    format!("{files}  +{added} −{removed}")
}

impl ChangesPane {
    fn small(&self) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text2)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let says = "What changed in the checkout of the tab in front";
        let folded = self.every_card_folded();
        let (picture, words) = match folded {
            true => (Icon::DOWN, "Expand All"),
            false => (Icon::COLLAPSE, "Collapse All"),
        };
        let fold = (!self.files().is_empty()).then(|| {
            button("fold all", picture, px(20.0), words, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.fold_all(!folded, cx)))
        });
        let again = button("read again", Icon::REFRESH, px(20.0), "Refresh", theme)
            .on_click(cx.listener(|this, _, _, cx| this.reads(cx)));
        let close = button("close the changes", Icon::CLOSE, px(20.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let says_review = "Review the branch over the tabs, side by side";
        let review = button("review the branch", Icon::LIST, px(20.0), says_review, theme)
            .on_click(cx.listener(|this, _, window, cx| this.review(window, cx)));
        let keys = button("the changes' keys", Icon::KEYS, px(20.0), "Keys  ?", theme)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_keys(cx)));
        panel_header(CHANGES.name, says, theme)
            .children(fold)
            .child(keys)
            .child(review)
            .child(again)
            .child(close)
    }

    /// Uncommitted | Branch, with their counts.
    fn switch(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let read = self.read.as_ref().and_then(|it| it.as_ref().ok());
        let one = |scope: Scope, words: &'static str, says: &'static str| {
            let count = read.and_then(|it| match scope {
                Scope::Uncommitted => Some(it.files.len()),
                Scope::Branch => it.comparison.merge_base().map(|_| it.branch_files.len()),
            });
            let label: SharedString = match count {
                Some(count) => format!("{words} {count}").into(),
                None => words.into(),
            };
            let is_on = self.scope == scope;
            div()
                .id(words)
                .debug_selector(move || format!("scope {words}"))
                .role(Role::RadioButton)
                .aria_label(label.clone())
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
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose(scope, cx)))
        };
        let uncommitted = one(
            Scope::Uncommitted,
            "Uncommitted",
            "Staged, unstaged and untracked changes, against HEAD",
        );
        let branch = one(
            Scope::Branch,
            "Branch",
            "Everything since the branch left its base, committed or not",
        );
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .mx(px(8.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(theme.tab)
            .text_size(px(11.0))
            .child(uncommitted)
            .child(branch)
    }

    /// Stage All, Unstage All and Commit, over the uncommitted list.
    fn verbs(&self, cx: &Context<Self>) -> Option<Div> {
        let read = self.read.as_ref()?.as_ref().ok()?;
        if self.shown_scope() != Scope::Uncommitted || read.files.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let all_staged = read.files.iter().all(|it| it.staged && !it.unstaged);
        let staging = match all_staged {
            true => push("Unstage All", false, theme)
                .debug_selector(|| "Unstage All".into())
                .on_click(cx.listener(|this, _, _, cx| this.unstage_all(cx))),
            false => push("Stage All", false, theme)
                .debug_selector(|| "Stage All".into())
                .on_click(cx.listener(|this, _, _, cx| this.stage_all(cx))),
        };
        let commit = (!self.composing).then(|| {
            push("Commit…", true, theme)
                .debug_selector(|| "Commit…".into())
                .on_click(cx.listener(|this, _, window, cx| this.compose(window, cx)))
        });
        let line = format!("{} · {} staged", counts(&read.files), staged_count(&read.files));
        let by_reason = self.by_reason;
        let grouped = div()
            .id("by reason")
            .debug_selector(|| "By Reason".into())
            .role(Role::CheckBox)
            .aria_label("By Reason")
            .aria_toggled(if by_reason { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .flex_none()
            .px(px(6.0))
            .py(px(1.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(11.0))
            .cursor_pointer()
            .when(by_reason, |it| it.bg(theme.row_selected).text_color(theme.text))
            .when(!by_reason, |it| it.text_color(theme.text2))
            .tooltip(tip(
                "The changes not staged, under what the agent said making them — stage or \
                 commit one reason alone",
                theme,
            ))
            .child("By Reason")
            .on_click(cx.listener(move |this, _, _, cx| this.set_by_reason(!by_reason, cx)));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(6.0))
                .child(self.small().flex_1().min_w_0().truncate().child(line))
                .child(grouped)
                .child(staging)
                .children(commit),
        )
    }

    /// Push, where the branch has commits its upstream hasn't — or has none.
    fn push_line(&self, cx: &Context<Self>) -> Option<Div> {
        let words = self.push_words()?;
        let theme = &self.theme;
        let push_ = push(if self.pushing { "Pushing…" } else { "Push" }, false, theme)
            .debug_selector(|| "Push".into())
            .tooltip(tip("Push the branch; the first time, it gets an upstream", theme))
            .on_click(cx.listener(|this, _, window, cx| this.push(window, cx)));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .pt(px(6.0))
                .child(icon(Icon::UP, px(11.0), theme.text2))
                .child(self.small().flex_1().min_w_0().truncate().child(words))
                .child(push_),
        )
    }

    /// The operation that stopped, each file still in conflict and what is
    /// done with it: Take Ours, Take Theirs, Mark Resolved, Open.
    fn conflicts(&self, cx: &Context<Self>) -> Option<Div> {
        if self.shown_scope() != Scope::Uncommitted {
            return None;
        }
        let read = self.read.as_ref()?.as_ref().ok()?;
        let progress = read.conflicts.as_ref()?;
        let theme = self.theme;
        let operation = progress.operation;
        let title = match operation {
            Some(it) => format!("{} · {}", it.title(), progress.counter()),
            None => format!("Conflicts · {}", progress.counter()),
        };
        let mut head = div().flex().items_center().gap(px(6.0)).child(
            div()
                .debug_selector(|| "the conflicts".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.orange_text)
                .child(title),
        );
        if !progress.unresolved.is_empty() {
            head = head.child(
                push("Ask an Agent", false, &theme)
                    .debug_selector(|| "Ask an Agent about the conflicts".into())
                    .tooltip(tip("Hand the files to an agent; the continue stays yours", &theme))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask_agent_about_conflicts(window, cx)
                    })),
            );
        }
        if operation.is_some() {
            head = head
                .child(
                    push("Abort", false, &theme).debug_selector(|| "Abort".into()).on_click(
                        cx.listener(|this, _, window, cx| this.abort_operation(window, cx)),
                    ),
                )
                .child(
                    push("Continue", true, &theme)
                        .debug_selector(|| "Continue".into())
                        .when(!progress.unresolved.is_empty(), |it| it.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| this.continue_operation(cx))),
                );
        }
        let titles = operation
            .unwrap_or(overterm_git::state::InProgress::Merge)
            .side_titles(read.branch.as_deref());
        let shown = 12;
        let rows = progress.unresolved.iter().take(shown).enumerate().map(|(at, file)| {
            let conflict = overterm_git::conflict::MergeConflict::of(file);
            let ours = overterm_git::conflict::MergeConflict::take_title(
                overterm_git::conflict::Side::Ours,
                conflict.as_ref(),
                (&titles.0, &titles.1),
            );
            let theirs = overterm_git::conflict::MergeConflict::take_title(
                overterm_git::conflict::Side::Theirs,
                conflict.as_ref(),
                (&titles.0, &titles.1),
            );
            let small = |id: &'static str, words: &'static str, says: String| {
                div()
                    .id((id, at))
                    .flex_none()
                    .px(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .text_size(px(10.0))
                    .cursor_pointer()
                    .hover(move |it| it.bg(theme.row_hovered))
                    .tooltip(tip(says, &theme))
                    .child(words)
            };
            let (a, b, c, d) =
                (file.path.clone(), file.path.clone(), file.path.clone(), file.path.clone());
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .h(px(HIGH))
                .child(div().flex_none().text_color(color(tones::FAILED)).child("!"))
                .child(
                    div()
                        .debug_selector({
                            let path = file.path.clone();
                            move || format!("conflict {path}")
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(file.path.clone()),
                )
                .child(
                    self.small().flex_none().text_color(theme.text3).child(progress.detail(file)),
                )
                .child(small("ours", "Ours", ours).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.take_side(&a, overterm_git::conflict::Side::Ours, window, cx);
                    },
                )))
                .child(small("theirs", "Theirs", theirs).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.take_side(&b, overterm_git::conflict::Side::Theirs, window, cx);
                    },
                )))
                .child(
                    small("resolved", "Resolved", "Mark it resolved as it stands (git add)".into())
                        .debug_selector({
                            let path = file.path.clone();
                            move || format!("resolved {path}")
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.mark_resolved(&c, window, cx)
                        })),
                )
                .child(small("open", "Open", "Open it in the editor".into()).on_click(
                    cx.listener(move |this, _, window, cx| this.open_file(&d, window, cx)),
                ))
        });
        let more = progress.unresolved.len().checked_sub(shown).filter(|it| *it > 0);
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(2.0))
                .mx(px(8.0))
                .mt(px(6.0))
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(theme.orange_text.opacity(0.08))
                .child(head)
                .children(rows)
                .children(more.map(|it| self.small().child(format!("and {it} more in the list")))),
        )
    }

    /// Branch: the commits since it left its base, folded under their count.
    fn commits(&self, cx: &Context<Self>) -> Option<Div> {
        if self.shown_scope() != Scope::Branch {
            return None;
        }
        let read = self.read.as_ref()?.as_ref().ok()?;
        if read.commits.is_empty() {
            return None;
        }
        let theme = self.theme;
        let open = self.commits_open;
        let count = crate::scope::commit_count(read.commits.len(), read.more_commits);
        let head = div()
            .id("the branch's commits")
            .debug_selector(|| "the branch's commits".into())
            .role(Role::Button)
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .child(icon(if open { Icon::DOWN } else { Icon::MORE }, px(10.0), theme.text3))
            .child(self.small().child(count))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_commits(cx)));
        let rows = open.then(|| {
            div().id("commits").max_h(px(180.0)).overflow_y_scroll().flex().flex_col().children(
                read.commits.iter().map(|commit| {
                    let says = match commit.body.trim() {
                        "" => commit.subject.clone(),
                        body => format!("{}\n\n{body}", commit.subject),
                    };
                    div()
                        .id(SharedString::from(format!("commit {}", commit.short)))
                        .debug_selector({
                            let short = commit.short.clone();
                            move || format!("commit {short}")
                        })
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .h(px(HIGH))
                        .tooltip(tip(says, &theme))
                        .child(
                            div()
                                .flex_none()
                                .font_family("monospace")
                                .text_color(theme.text3)
                                .child(commit.short.clone()),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone()))
                        .child(
                            self.small()
                                .flex_none()
                                .text_color(theme.text3)
                                .child(commit.date.clone()),
                        )
                }),
            )
        });
        Some(
            div().flex().flex_none().flex_col().px(px(12.0)).pt(px(6.0)).child(head).children(rows),
        )
    }

    /// The message, Amend, and the button.
    fn composer(&self, cx: &Context<Self>) -> Option<Div> {
        if !self.composing {
            return None;
        }
        let theme = &self.theme;
        let staged = self.read.as_ref().and_then(|it| it.as_ref().ok());
        let staged = staged.map_or(0, |it| staged_count(&it.files));
        let words = match (self.committing, self.amend, staged) {
            (true, _, _) => "Committing…",
            (_, true, _) => "Amend",
            (_, _, 0) => "Commit All",
            _ => "Commit",
        };
        let amend = self.amend;
        let ticked = div()
            .id("amend")
            .debug_selector(|| "Amend".into())
            .role(Role::CheckBox)
            .aria_label("Amend the last commit")
            .aria_toggled(if amend { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .tooltip(tip("Change the last commit instead of making a new one", theme))
            .child(icon(if amend { Icon::CHECK } else { Icon::PLUS }, px(11.0), theme.text2))
            .child("Amend")
            .on_click(cx.listener(move |this, _, _, cx| this.set_amend(!amend, cx)));
        let cancel = push("Cancel", false, theme).on_click(cx.listener(|this, _, window, cx| {
            this.composing = false;
            window.focus(&this.focus, cx);
            cx.notify();
        }));
        let can_draft = self.can_draft(cx);
        let draft = push("Draft", false, theme)
            .debug_selector(|| "Draft".into())
            .tooltip(tip(
                "A message from why the agents changed these files, written as the last \
                 commits are: nothing leaves the computer",
                theme,
            ))
            .when(!can_draft, |it| it.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| this.draft(cx)));
        let commit = push(words, true, theme)
            .debug_selector(|| "Commit".into())
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)));
        let field = div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.message.clone());
        let row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(self.small().flex_1().child(ticked))
            .child(draft)
            .child(cancel)
            .child(commit);
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(6.0))
                .px(px(10.0))
                .pb(px(8.0))
                .child(field)
                .child(row),
        )
    }

    fn file_row(&self, at: usize, file: &ChangedFile, cx: &Context<Self>) -> Stateful<Div> {
        let theme = self.theme;
        let is_marked = self.marked.as_ref() == Some(&file.path);
        let is_folded = self.is_folded(&file.path);
        let uncommitted = self.shown_scope() == Scope::Uncommitted;
        let count = |sign: &str, many: Option<i64>, ink: Hsla| {
            let many = many.filter(|it| *it > 0)?;
            Some(div().flex_none().text_color(ink).child(format!("{sign}{many}")))
        };
        let name = name(file);
        let (path, selector) = (file.path.clone(), format!("changed {}", file.path));
        let staged_whole = file.staged && !file.unstaged;
        let stage = uncommitted.then(|| {
            let (picture, says) = match staged_whole {
                true => (Icon::CHECK, "Unstage"),
                false => (Icon::PLUS, "Stage"),
            };
            let file = file.clone();
            button(("stage", at), picture, px(18.0), says, &theme)
                .debug_selector({
                    let path = file.path.clone();
                    move || format!("stage {path}")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_staged(&file, cx);
                }))
        });
        let discard = uncommitted.then(|| {
            let file = file.clone();
            button(("discard", at), Icon::BACK_IN_TIME, px(18.0), "Discard Changes…", &theme)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.discard(&file, window, cx);
                }))
        });
        let opens = (file.kind != status::Kind::Deleted).then(|| {
            let path = file.path.clone();
            button(("open", at), Icon::FILE, px(18.0), "Open in Editor", &theme).on_click(
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_file(&path, window, cx);
                }),
            )
        });
        let staged_words = match (file.staged, file.unstaged) {
            (true, false) => ", staged",
            (true, true) => ", partly staged",
            _ => "",
        };
        let hovered = theme.row_hovered;
        div()
            .id(("file", at))
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(format!("{name}, {}{staged_words}", file.kind.name()))
            .aria_expanded(!is_folded)
            .h(px(HIGH))
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .when(is_marked, |it| it.bg(theme.row_selected))
            .hover(move |it| it.bg(hovered))
            .child(icon(if is_folded { Icon::UP } else { Icon::DOWN }, px(9.0), theme.text3))
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .text_color(tone(file.kind, &theme))
                    .child(file.kind.letter()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font(plain())
                    .text_ellipsis_middle()
                    .whitespace_nowrap()
                    .child(name),
            )
            .children(count("+", file.added, theme.green_text))
            .children(count("−", file.removed, color(tones::FAILED)))
            .children(stage)
            .children(discard)
            .children(opens)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(&path, cx)))
    }

    /// A hunk's head, with what can be done to it or to the lines picked in it.
    fn hunk_row(&self, at: usize, path: &str, card: &Card, line: &Line, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let text =
            div().flex_1().min_w_0().truncate().text_color(theme.text3).child(line.text.clone());
        let mut row = div().h(px(HIGH)).flex().items_center().gap(px(4.0)).px(px(8.0)).child(text);
        let Some(hunk) = card.hunks.get(&line.id) else { return row };
        let picked = self.picks.get(path).filter(|it| {
            it.lines.first().is_some_and(|first| card.hunk_of.get(first) == Some(&line.id))
        });
        let lines = if picked.is_some() { " Lines" } else { "" };
        let verbs: &[(Action, &str)] = match hunk.side {
            crate::card::Side::Staged => &[(Action::Unstage, "Unstage")],
            crate::card::Side::Unstaged if hunk.discardable => {
                &[(Action::Stage, "Stage"), (Action::Discard, "Discard")]
            }
            crate::card::Side::Unstaged => &[(Action::Stage, "Stage")],
        };
        for (action, words) in verbs {
            let (path, id, action) = (path.to_owned(), line.id, *action);
            let words: SharedString = format!("{words}{lines}").into();
            let selector = format!("{words} {path} {id}");
            let verb = div()
                .id(SharedString::from(format!("{at} {words}")))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .aria_label(words.clone())
                .flex_none()
                .px(px(6.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.menu_edge)
                .text_size(px(10.0))
                .text_color(theme.text2)
                .cursor_pointer()
                .hover({
                    let hovered = theme.row_hovered;
                    move |it| it.bg(hovered)
                })
                .child(words)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.act(&path, id, action, window, cx);
                }));
            row = row.child(verb);
        }
        row
    }

    fn line_row(
        &self,
        at: usize,
        path: &str,
        card: &Card,
        line: &Line,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        if line.kind == Kind::Hunk {
            return self.hunk_row(at, path, card, line, cx).into_any_element();
        }
        let failed = color(tones::FAILED);
        let (sign, ink, ground) = match line.kind {
            Kind::Added => ("+", theme.green_text, Some(theme.green_text.opacity(0.10))),
            Kind::Removed => ("−", failed, Some(failed.opacity(0.10))),
            Kind::Context => (" ", theme.text2, None),
            Kind::Hunk | Kind::Meta => ("", theme.text3, None),
        };
        let is_picked = self.picks.get(path).is_some_and(|it| it.lines.contains(&line.id));
        let can_pick = card.hunk_of.contains_key(&line.id);
        let number = |it: Option<i64>| {
            div()
                .flex_none()
                .w(px(34.0))
                .text_right()
                .text_color(theme.text3)
                .child(it.map(|it| it.to_string()).unwrap_or_default())
        };
        let (path, id) = (path.to_owned(), line.id);
        let gutter = div()
            .id(("gutter", at))
            .flex()
            .flex_none()
            .gap(px(4.0))
            .child(number(line.old))
            .child(number(line.new))
            .when(can_pick, |it| {
                it.cursor_pointer()
                    .tooltip(tip(
                        "Press a changed line’s numbers to pick it, ⇧-press to pick a range: the \
                         hunk’s buttons then act on those lines alone",
                        theme,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.pick(&path, id, event.modifiers.shift, cx);
                        }),
                    )
            });
        div()
            .h(px(HIGH))
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(4.0))
            .font(plain())
            .text_size(px(11.0))
            .when_some(ground, |it, ground| it.bg(ground))
            .when(is_picked, |it| it.bg(theme.accent.opacity(0.28)))
            .child(gutter)
            .child(div().flex_none().w(px(8.0)).text_color(ink).child(sign))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(ink)
                    .child(line.text.clone()),
            )
            .into_any_element()
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let files = self.files();
        let dim = |words: &str| {
            self.small()
                .h(px(HIGH))
                .flex()
                .items_center()
                .px(px(48.0))
                .text_color(self.theme.text3)
                .child(words.to_owned())
        };
        let mut drawn = Vec::with_capacity(range.len());
        for row in self.rows.get(range.clone()).unwrap_or_default() {
            let Some(file) = files.get(row.file()) else { continue };
            let card = || self.open.get(&file.path).and_then(|it| it.card.as_ref());
            let element = match *row {
                Row::File(at) => self.file_row(at, file, cx).into_any_element(),
                Row::Why(at, index) => self.why_row(at, index, &file.path, cx).into_any_element(),
                Row::Line(at, index) => {
                    match card().and_then(|card| Some((card, card.lines.get(index)?))) {
                        Some((card, line)) => {
                            self.line_row(at * 100_000 + index, &file.path, card, line, cx)
                        }
                        None => div().h(px(HIGH)).into_any_element(),
                    }
                }
                Row::Reading(_) => dim("Reading…").into_any_element(),
                Row::NoLines(_) => {
                    dim("No lines to show: it isn’t text, or only its name or rights changed.")
                        .into_any_element()
                }
                Row::Cut(_) => dim("There is more of it than is shown here.").into_any_element(),
                Row::Unstaged(_) => dim("Not staged:").into_any_element(),
            };
            drawn.push(element);
        }
        drawn
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        // Any key closes the sheet, and does nothing else.
        if self.shows_keys {
            self.shows_keys = false;
            cx.stop_propagation();
            return cx.notify();
        }
        if overterm_resource_list::typed(event) == Some("?") {
            self.toggle_keys(cx);
            return cx.stop_propagation();
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.secondary(cx) && !modifiers.shift && event.keystroke.key == "c" {
            if let Some(text) = self.picked_text() {
                self.copy(text, cx);
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.walk(1, cx),
            "k" | "up" => self.walk(-1, cx),
            "enter" | "space" => {
                if let Some(path) = self.marked.clone() {
                    self.toggle_fold(&path, cx);
                }
            }
            "s" => {
                let file = self
                    .marked
                    .as_ref()
                    .and_then(|path| self.files().iter().find(|it| &it.path == path));
                if let Some(file) =
                    file.cloned().filter(|_| self.shown_scope() == Scope::Uncommitted)
                {
                    self.toggle_staged(&file, cx);
                }
            }
            "escape" if !self.picks.is_empty() => self.clear_picks(cx),
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// Files with something staged.
fn staged_count(files: &[ChangedFile]) -> usize {
    files.iter().filter(|it| it.staged).count()
}

impl Render for ChangesPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let note = self
            .scope_note()
            .map(|it| self.small().flex_none().px(px(14.0)).pt(px(4.0)).truncate().child(it));
        let failed = self.failed.clone().map(|it| {
            self.small()
                .flex_none()
                .px(px(14.0))
                .py(px(4.0))
                .text_color(color(tones::FAILED))
                .child(it)
        });
        let empty =
            self.empty().map(|it| div().px(px(14.0)).py(px(8.0)).text_color(theme.text3).child(it));
        let list = match self.reason_list(cx) {
            Some(groups) => groups.into_any_element(),
            None => uniform_list("changed files", self.rows.len(), cx.processor(Self::rows))
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .px(px(4.0))
                .into_any_element(),
        };
        div()
            .id("the changes")
            .debug_selector(|| "the changes".into())
            .key_context("Changes")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                }),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .font_weight(FontWeight::NORMAL)
            .child(self.header(cx))
            .child(self.switch(cx))
            .children(self.push_line(cx))
            .children(self.conflicts(cx))
            .children(self.commits(cx))
            .children(note)
            .children(self.verbs(cx))
            .children(self.composer(cx))
            .children(failed)
            .children(empty)
            .child(list)
            .children(self.shows_keys.then(|| self.sheet(cx)))
    }
}
