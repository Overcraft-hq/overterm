//! The panel drawn, the pointer and the keys.

use std::ops::Range;
use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, SharedString, Stateful, Window, div, prelude::*, px, uniform_list,
};
use overterm_git::branch_tree::BranchNode;
use overterm_git::history::HistoryEdit;
use overterm_git::log::{CommitRef, RefKind};
use overterm_github::pull_request::{Overall, State};
use overterm_window::{
    ChromeTheme, Icon, button, color, icon, panel_header, push, status as tones, tip,
};

use crate::OVERGIT;
use crate::gutter;
use crate::panel::OvergitPanel;
use crate::section::{Row, Section};

/// Every row is this high: only those in sight are drawn, and the graph's
/// lines meet from one row to the next.
pub const HIGH: f32 = 22.0;

fn ref_tone(kind: RefKind, theme: &ChromeTheme) -> Hsla {
    match kind {
        RefKind::Head | RefKind::Branch => theme.green_text,
        RefKind::Remote => theme.accent_text,
        RefKind::Tag => theme.orange_text,
    }
}

impl OvergitPanel {
    fn small(&self) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text2)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let says = "The history, branches and stashes of the tab's checkout";
        let again = button("read again", Icon::REFRESH, px(20.0), "Refresh", theme)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        panel_header(OVERGIT.name, says, theme).child(again)
    }

    /// The branch, its upstream, Fetch, Pull and Push; an operation that stopped.
    fn overview(&self, cx: &Context<Self>) -> Option<Div> {
        let overview = self.overview.as_ref()?.as_ref()?;
        let theme = &self.theme;
        let name = match (&overview.branch, &overview.head) {
            (Some(branch), _) => branch.clone(),
            (None, Some(head)) => format!("detached at {}", &head[..head.len().min(7)]),
            (None, None) => "no commits yet".to_owned(),
        };
        let tracking = &overview.tracking;
        let upstream = match &tracking.upstream {
            Some(upstream) => {
                let mut words = upstream.clone();
                if tracking.ahead > 0 {
                    words.push_str(&format!("  ↑{}", tracking.ahead));
                }
                if tracking.behind > 0 {
                    words.push_str(&format!("  ↓{}", tracking.behind));
                }
                words
            }
            None if overview.branch.is_some() => "not pushed yet".to_owned(),
            None => String::new(),
        };
        let busy = self.is_doing();
        let verb = |words: &'static str, says: &'static str| {
            push(words, false, theme)
                .debug_selector(move || words.into())
                .tooltip(tip(says, theme))
                .when(busy, |it| it.opacity(0.5))
        };
        let fetch = verb("Fetch", "Fetch every remote, pruning what they deleted")
            .on_click(cx.listener(|this, _, _, cx| this.fetch(cx)));
        let pull = verb("Pull", "Fast-forward the branch to its upstream")
            .on_click(cx.listener(|this, _, _, cx| this.pull(cx)));
        let push_ = verb("Push", "Push the branch; the first time, it gets an upstream")
            .on_click(cx.listener(|this, _, window, cx| this.push(window, cx)));
        let line = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(icon(Icon::BRANCH, px(12.0), theme.text2))
            .child(
                div()
                    .debug_selector(|| "the branch".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );
        let verbs = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(self.small().flex_1().min_w_0().truncate().child(upstream))
            .child(fetch)
            .child(pull)
            .child(push_);
        let stopped = overview.in_progress.map(|operation| {
            let go = push("Continue", true, theme)
                .debug_selector(|| "Continue".into())
                .on_click(cx.listener(|this, _, _, cx| this.continue_operation(cx)));
            let abort = push("Abort", false, theme)
                .debug_selector(|| "Abort".into())
                .on_click(cx.listener(|this, _, window, cx| this.abort_operation(window, cx)));
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(theme.orange_text.opacity(0.12))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.orange_text)
                        .child(format!("{} stopped", operation.title())),
                )
                .child(abort)
                .child(go)
        });
        let running = self.running.map(|it| self.small().child(it));
        let said = self.said.clone().map(|it| {
            let done = button("done with what was said", Icon::CLOSE, px(16.0), "Dismiss", theme)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.said = None;
                    cx.notify();
                }));
            div()
                .debug_selector(|| "what was said".into())
                .flex()
                .gap(px(6.0))
                .child(self.small().flex_1().min_w_0().child(it))
                .child(done)
        });
        let failed = self.failed.clone().map(|it| {
            self.small()
                .debug_selector(|| "what failed".into())
                .text_color(color(tones::FAILED))
                .child(it)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .pb(px(6.0))
                .child(line)
                .child(verbs)
                .children(stopped)
                .children(running)
                .children(said)
                .children(failed),
        )
    }

    fn filter(&self) -> Option<Div> {
        if !self.is_open(Section::Branches) || self.branches().is_empty() {
            return None;
        }
        let theme = &self.theme;
        Some(
            div()
                .flex_none()
                .mx(px(10.0))
                .mb(px(4.0))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.menu_edge)
                .bg(theme.term)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.query.clone()),
        )
    }

    fn row_base(&self, id: (&'static str, usize), at: usize) -> Stateful<Div> {
        let theme = self.theme;
        let is_marked = self.marked == Some(at);
        div()
            .id(id)
            .h(px(HIGH))
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .rounded(px(5.0))
            .when(is_marked, |it| it.bg(theme.row_selected))
            .hover(move |it| it.bg(theme.row_hovered))
    }

    fn header_row(&self, at: usize, section: Section, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let open = self.is_open(section);
        let count = self.sections.count(section).map(|it| it.to_string());
        self.row_base(("section", at), at)
            .debug_selector(move || format!("section {}", section.title()))
            .role(Role::Button)
            .aria_label(section.title())
            .aria_expanded(open)
            .cursor_pointer()
            .child(icon(if open { Icon::DOWN } else { Icon::MORE }, px(10.0), theme.text3))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text2)
                    .child(section.title().to_uppercase()),
            )
            .children(count.map(|it| self.small().text_color(theme.text3).child(it)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.marked = Some(at);
                this.toggle(section, cx);
            }))
            .into_any_element()
    }

    fn chip(&self, reference: &CommitRef) -> Div {
        let ink = ref_tone(reference.kind, &self.theme);
        div()
            .flex_none()
            .px(px(4.0))
            .rounded(px(4.0))
            .text_size(px(10.0))
            .text_color(ink)
            .bg(ink.opacity(0.14))
            .when(reference.head, |it| it.font_weight(FontWeight::SEMIBOLD))
            .child(reference.name.clone())
    }

    fn commit_row(&self, at: usize, index: usize, cx: &Context<Self>) -> AnyElement {
        let Some(history) = self.history() else { return div().h(px(HIGH)).into_any_element() };
        let (Some(commit), Some(graph)) = (history.commits.get(index), history.graph.get(index))
        else {
            return div().h(px(HIGH)).into_any_element();
        };
        let theme = self.theme;
        let is_selected = self.selected.as_deref() == Some(commit.sha.as_str());
        let sha = commit.sha.clone();
        let label: SharedString = format!("{} {}", commit.short, commit.subject).into();
        self.row_base(("commit", at), at)
            .debug_selector({
                let short = commit.short.clone();
                move || format!("commit {short}")
            })
            .role(Role::ListItem)
            .aria_label(label)
            .pl(px(4.0))
            .when(is_selected, |it| it.bg(theme.row_selected))
            .child(gutter::gutter(graph.clone(), history.lanes, HIGH))
            .children(commit.refs.iter().take(3).map(|it| self.chip(it)))
            .child(div().flex_1().min_w_0().truncate().child(commit.subject.clone()))
            .child(self.small().flex_none().text_color(theme.text3).child(commit.relative.clone()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.marked = Some(at);
                this.select(&sha, cx);
                if event.click_count() >= 2 {
                    this.review(&sha, window, cx);
                }
            }))
            .into_any_element()
    }

    fn branch_row(&self, at: usize, node: &BranchNode, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let indent = px(8.0 + node.depth as f32 * 12.0);
        let Some(branch) = node.branch.clone() else {
            let (id, open) = (node.id.clone(), self.folders.contains(&node.id));
            return self
                .row_base(("folder", at), at)
                .pl(indent)
                .role(Role::Button)
                .aria_expanded(open)
                .cursor_pointer()
                .child(icon(if open { Icon::DOWN } else { Icon::MORE }, px(10.0), theme.text3))
                .child(icon(Icon::FOLDER, px(12.0), theme.text3))
                .child(div().flex_1().min_w_0().truncate().child(node.name.clone()))
                .child(self.small().text_color(theme.text3).child(node.count.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.marked = Some(at);
                    this.toggle_folder(&id, cx);
                }))
                .into_any_element();
        };
        let is_current = !branch.remote && self.current_branch() == Some(branch.name.as_str());
        let mut said = String::new();
        if branch.ahead > 0 {
            said.push_str(&format!("↑{} ", branch.ahead));
        }
        if branch.behind > 0 {
            said.push_str(&format!("↓{}", branch.behind));
        }
        if branch.gone {
            said = "gone".into();
        }
        let delete = (!branch.remote && !is_current).then(|| {
            let branch = branch.clone();
            button(("delete branch", at), Icon::CLOSE, px(16.0), "Delete Branch…", &theme)
                .debug_selector({
                    let name = branch.name.clone();
                    move || format!("delete {name}")
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.delete_branch(&branch, window, cx);
                }))
        });
        let name = branch.name.clone();
        self.row_base(("branch", at), at)
            .debug_selector(move || format!("branch {name}"))
            .role(Role::ListItem)
            .aria_label(SharedString::from(branch.name.clone()))
            .pl(indent + px(16.0))
            .tooltip(tip(format!("{}\nDouble-click to check it out", branch.subject), &theme))
            .child(icon(
                if is_current { Icon::CHECK } else { Icon::BRANCH },
                px(11.0),
                if is_current { theme.green_text } else { theme.text3 },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(is_current, |it| it.font_weight(FontWeight::SEMIBOLD))
                    .child(node.name.clone()),
            )
            .child(self.small().flex_none().text_color(theme.text3).child(said))
            .children(delete)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.marked = Some(at);
                if event.click_count() >= 2 {
                    this.check_out(&branch, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn plain_row(
        &self,
        at: usize,
        name: &'static str,
        main: String,
        side: String,
        selector: String,
    ) -> Stateful<Div> {
        let theme = self.theme;
        self.row_base((name, at), at)
            .debug_selector(move || selector.clone())
            .role(Role::ListItem)
            .pl(px(24.0))
            .child(div().flex_1().min_w_0().truncate().child(main))
            .child(
                self.small()
                    .flex_none()
                    .max_w(px(160.0))
                    .truncate()
                    .text_color(theme.text3)
                    .child(side),
            )
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme;
        let mut drawn = Vec::with_capacity(range.len());
        for (offset, row) in self.rows.get(range.clone()).unwrap_or_default().iter().enumerate() {
            let at = range.start + offset;
            let element = match row {
                Row::Header(section) => self.header_row(at, *section, cx),
                Row::Commit(index) => self.commit_row(at, *index, cx),
                Row::Older => self
                    .row_base(("older", at), at)
                    .debug_selector(|| "Older commits".into())
                    .pl(px(24.0))
                    .cursor_pointer()
                    .text_color(theme.accent_text)
                    .child("Older commits…")
                    .on_click(cx.listener(|this, _, _, cx| this.older(cx)))
                    .into_any_element(),
                Row::Stack(index) => self.stack_row(at, *index, cx),
                Row::StackBranch(stack, row) => self.stack_branch_row(at, *stack, *row, cx),
                Row::Branch(node) => self.branch_row(at, node, cx),
                Row::Pull(index) => {
                    let Some(Ok(pulls)) = &self.sections.pulls else { continue };
                    let Some(pull) = pulls.get(*index) else { continue };
                    let number = pull.number;
                    let ink = match pull.checks.overall() {
                        Overall::Passing => theme.green_text,
                        Overall::Failing => color(tones::FAILED),
                        Overall::Pending => theme.orange_text,
                        Overall::None => theme.text3,
                    };
                    let draft = if pull.state == State::Draft { " · draft" } else { "" };
                    self.plain_row(
                        at,
                        "pull",
                        format!("#{} {}", pull.number, pull.title),
                        format!("{}{draft}", pull.branch),
                        format!("pull request {}", pull.number),
                    )
                    .child(icon(Icon::DISC, px(7.0), ink))
                    .tooltip(tip("Click to show it in the pull request pane", &theme))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.marked = Some(at);
                        this.open_pull(number, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
                }
                Row::Worktree(index) => {
                    let Some(Ok(worktrees)) = &self.sections.worktrees else { continue };
                    let Some(tree) = worktrees.get(*index) else { continue };
                    let path = PathBuf::from(&tree.path);
                    let here = self.front.as_deref() == Some(path.as_path());
                    let side = if here { "here".to_owned() } else { tree.path.clone() };
                    let note = self.notes.get(&tree.path).map(|note| {
                        let (name, file) = (tree.display_name(), note.file.clone());
                        let count = (!note.open.is_empty()).then(|| note.open.len().to_string());
                        button("branch note", Icon::NOTES, px(20.0), note.says.clone(), &theme)
                            .debug_selector(move || format!("note of {name}"))
                            .when_some(count, |it, count| {
                                let count = self.small().flex_none().child(count);
                                it.w_auto().px(px(4.0)).gap(px(3.0)).child(count)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_file(&file, window, cx);
                            }))
                    });
                    self.plain_row(
                        at,
                        "worktree",
                        tree.display_name(),
                        side,
                        format!("worktree {}", tree.display_name()),
                    )
                    .children(note)
                    .tooltip(tip(
                        format!("{}\nDouble-click for a terminal there", tree.path),
                        &theme,
                    ))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.marked = Some(at);
                        if event.click_count() >= 2 {
                            this.open_worktree(&path, window, cx);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
                }
                Row::Stash(index) => {
                    let Some(Ok(stashes)) = &self.sections.stashes else { continue };
                    let Some(stash) = stashes.get(*index).cloned() else { continue };
                    let (apply, pop, drop) = (stash.clone(), stash.clone(), stash.clone());
                    self.plain_row(
                        at,
                        "stash",
                        stash.subject.clone(),
                        stash.relative.clone(),
                        format!("stash {}", stash.reference),
                    )
                    .child(
                        button(("apply", at), Icon::CHECK, px(16.0), "Apply", &theme).on_click(
                            cx.listener(move |this, _, _, cx| this.stash_apply(&apply, cx)),
                        ),
                    )
                    .child(
                        button(("pop", at), Icon::UP, px(16.0), "Pop", &theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.stash_pop(&pop, cx))),
                    )
                    .child(
                        button(("drop", at), Icon::CLOSE, px(16.0), "Drop…", &theme)
                            .debug_selector({
                                let reference = stash.reference.clone();
                                move || format!("drop {reference}")
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.stash_drop(&drop, window, cx)
                            })),
                    )
                    .into_any_element()
                }
                Row::Tag(index) => {
                    let Some(Ok(tags)) = &self.sections.tags else { continue };
                    let Some(tag) = tags.get(*index) else { continue };
                    let sha = tag.sha.clone();
                    self.plain_row(
                        at,
                        "tag",
                        tag.name.clone(),
                        tag.subject.clone(),
                        format!("tag {}", tag.name),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.marked = Some(at);
                        this.select(&sha, cx);
                    }))
                    .into_any_element()
                }
                Row::Remote(index) => {
                    let Some(Ok(remotes)) = &self.sections.remotes else { continue };
                    let Some(remote) = remotes.get(*index) else { continue };
                    let url = remote.url.clone();
                    self.plain_row(
                        at,
                        "remote",
                        remote.name.clone(),
                        remote.url.clone(),
                        format!("remote {}", remote.name),
                    )
                    .tooltip(tip("Click to copy its address", &theme))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.marked = Some(at);
                        this.copy(url.clone(), cx);
                    }))
                    .into_any_element()
                }
                Row::Reflog(index) => {
                    let Some(Ok(reflog)) = &self.sections.reflog else { continue };
                    let Some(entry) = reflog.get(*index) else { continue };
                    let sha = entry.sha.clone();
                    self.plain_row(
                        at,
                        "reflog",
                        entry.subject.clone(),
                        entry.relative.clone(),
                        format!("reflog {}", entry.selector),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.marked = Some(at);
                        this.select(&sha, cx);
                    }))
                    .into_any_element()
                }
                Row::Note(section, words) => {
                    let failed = !words.ends_with('…') && !words.ends_with('.');
                    let ink = if failed { color(tones::FAILED) } else { theme.text3 };
                    self.small()
                        .debug_selector({
                            let section = section.title();
                            move || format!("note {section}")
                        })
                        .h(px(HIGH))
                        .flex()
                        .items_center()
                        .px(px(24.0))
                        .truncate()
                        .text_color(ink)
                        .child(words.clone())
                        .into_any_element()
                }
            };
            drawn.push(element);
        }
        drawn
    }

    /// A stack's header: on its trunk, how many; Restack where it needs it, Push.
    fn stack_row(&self, at: usize, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(stack) = self.sections.stacks.get(index) else {
            return div().h(px(HIGH)).into_any_element();
        };
        let busy = self.is_doing();
        let verb = |id: &'static str, words: &'static str, says: &'static str| {
            div()
                .id((id, index))
                .debug_selector(move || format!("{id} {index}"))
                .flex_none()
                .px(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(theme.accent_text)
                .hover(|it| it.bg(theme.row_hovered))
                .when(busy, |it| it.opacity(0.5))
                .tooltip(tip(says, &theme))
                .child(words)
        };
        let restack = stack.needs_restack().then(|| {
            let stack = stack.clone();
            verb(
                "restack",
                "Restack",
                "Rebase each branch onto the one below it, bottom up — asked first",
            )
            .on_click(cx.listener(move |this, _, window, cx| this.restack(&stack, window, cx)))
        });
        let push_ = {
            let stack = stack.clone();
            verb("push stack", "Push", "Push Stack: every branch, --force-with-lease — asked first")
                .on_click(
                    cx.listener(move |this, _, window, cx| this.push_stack(&stack, window, cx)),
                )
        };
        self.row_base(("stack", at), at)
            .debug_selector(move || format!("stack {index}"))
            .pl(px(24.0))
            .child(icon(Icon::BRANCH, px(10.0), theme.text3))
            .child(
                self.small().flex_1().min_w_0().truncate().text_color(theme.text3).child(format!(
                    "on {} · {} branches",
                    stack.trunk,
                    stack.rows.len()
                )),
            )
            .children(restack)
            .child(push_)
            .into_any_element()
    }

    /// A branch of a stack: indented by its depth, its pull request, "needs
    /// restack", and Retarget where its pull request's base merged.
    fn stack_branch_row(
        &self,
        at: usize,
        index: usize,
        row: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let current = self.current_branch().map(str::to_owned);
        let Some(row) = self.sections.stacks.get(index).and_then(|it| it.rows.get(row)) else {
            return div().h(px(HIGH)).into_any_element();
        };
        let is_current = current.as_deref() == Some(row.branch.as_str());
        let pull = row.pull_request.as_ref().map(|pull| {
            let ink = match pull.checks.overall() {
                Overall::Passing => theme.green_text,
                Overall::Failing => color(tones::FAILED),
                Overall::Pending => theme.orange_text,
                Overall::None => theme.text3,
            };
            self.small().flex_none().text_color(ink).child(format!("#{}", pull.number))
        });
        let needs = row.needs_restack.then(|| {
            let branch = row.branch.clone();
            div()
                .debug_selector(move || format!("needs restack {branch}"))
                .flex_none()
                .px(px(4.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(theme.orange_text.opacity(0.6))
                .text_size(px(9.0))
                .text_color(theme.orange_text)
                .child("needs restack")
        });
        let offer = row.pull_request.as_ref().zip(row.retarget.as_ref()).map(|(pull, to)| {
            overterm_github::stack::Retarget {
                number: pull.number,
                branch: row.branch.clone(),
                from: row.parent.name.clone(),
                to: to.clone(),
            }
        });
        let retarget = offer.map(|offer| {
            let words = format!("Retarget onto {}", offer.to);
            let branch = row.branch.clone();
            div()
                .id(("retarget", at))
                .debug_selector(move || format!("retarget {branch}"))
                .flex_none()
                .px(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_size(px(10.0))
                .text_color(theme.accent_text)
                .hover(|it| it.bg(theme.row_hovered))
                .tooltip(tip("gh pr edit --base — asked first", &theme))
                .child(words)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.retarget(offer.clone(), window, cx);
                }))
        });
        let help =
            format!("{}, on {} — from {}", row.branch, row.parent.name, row.parent.source.said());
        let branch = row.branch.clone();
        self.row_base(("stack branch", at), at)
            .debug_selector(move || format!("stack branch {branch}"))
            .pl(px(30.0 + row.depth as f32 * 14.0))
            .tooltip(tip(help, &theme))
            .child(self.small().flex_none().text_color(theme.text3).child("↳"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .when(is_current, |it| it.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if is_current { theme.text } else { theme.text2 })
                    .child(row.branch.clone()),
            )
            .children(pull)
            .children(needs)
            .children(retarget)
            .into_any_element()
    }

    /// An earlier commit of the branch edited: Reword, Squash into Parent, Fix
    /// Up into an older one, Drop — each asked first; a reword's field.
    fn edits(&self, sha: &str, cx: &Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        if let Some(rewording) = self.rewording.as_ref().filter(|it| it.commit.sha == sha) {
            let go = push("Reword", true, theme)
                .debug_selector(|| "Reword it".into())
                .on_click(cx.listener(|this, _, _, cx| this.reword(cx)));
            let cancel = push("Cancel", false, theme)
                .debug_selector(|| "Cancel the reword".into())
                .on_click(cx.listener(|this, _, _, cx| this.cancel_rewording(cx)));
            let (title, detail) = &rewording.plan.asked;
            return Some(
                div()
                    .debug_selector(|| "the reword".into())
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .child(self.small().child(detail.clone()))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.menu_edge)
                            .bg(theme.term)
                            .child(rewording.field.clone()),
                    )
                    .child(div().flex().gap(px(6.0)).child(div().flex_1()).child(cancel).child(go)),
            );
        }
        let commit = self.history()?.commits.iter().find(|it| it.sha == sha)?.clone();
        let has_branch = matches!(&self.overview, Some(Some(it)) if it.branch.is_some());
        let line = self.branch_line();
        let (squashes, older) = crate::editing::offers(&commit, &line, has_branch)?;
        let busy = self.is_doing() || self.in_progress();
        let verb = |words: &'static str, says: &'static str| {
            push(words, false, theme)
                .debug_selector(move || words.into())
                .tooltip(tip(says, theme))
                .when(busy, |it| it.opacity(0.5))
        };
        let edit = move |edit: HistoryEdit| {
            let commit = commit.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.edit_history(commit.clone(), edit.clone(), window, cx);
            })
        };
        let reword = verb("Reword…", "A new message; the commits after it are made again")
            .on_click(edit(HistoryEdit::Reword));
        let squash = squashes.then(|| {
            verb("Squash into Parent…", "One commit with both messages")
                .on_click(edit(HistoryEdit::SquashIntoParent))
        });
        let fixup = (!older.is_empty()).then(|| {
            let open = self.fixup_open;
            verb(
                if open { "Fix Up into ▾" } else { "Fix Up into…" },
                "Its changes into an older commit, whose message stays",
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fixup_open = !this.fixup_open;
                cx.notify();
            }))
        });
        let drop = verb("Drop…", "Its changes leave the branch").on_click(edit(HistoryEdit::Drop));
        let targets = self.fixup_open.then(|| {
            div().flex().flex_col().gap(px(2.0)).children(older.iter().enumerate().map(
                |(at, target)| {
                    let words = if at == 0 {
                        format!("Parent — {} {}", target.short, target.subject)
                    } else {
                        format!("{} {}", target.short, target.subject)
                    };
                    let words: String = words.chars().take(70).collect();
                    let into = target.sha.clone();
                    div()
                        .id(("fix up into", at))
                        .debug_selector(move || format!("fix up into {at}"))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|it| it.bg(theme.row_hovered))
                        .text_size(px(11.0))
                        .truncate()
                        .child(words)
                        .on_click(edit(HistoryEdit::Fixup { into }))
                },
            ))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(reword)
                        .children(squash)
                        .children(fixup)
                        .child(drop),
                )
                .children(targets),
        )
    }

    /// The commit opened: its message, who and when, its files; Review.
    fn detail(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let sha = self.selected.clone()?;
        let theme = &self.theme;
        let close = button("close the commit", Icon::CLOSE, px(18.0), "Close", theme)
            .on_click(cx.listener(|this, _, _, cx| this.deselect(cx)));
        let review = push("Review", true, theme)
            .debug_selector(|| "Review the commit".into())
            .tooltip(tip("Its files side by side, over the tabs", theme))
            .on_click(cx.listener({
                let sha = sha.clone();
                move |this, _, window, cx| this.review(&sha, window, cx)
            }));
        let copy = push("Copy SHA", false, theme).on_click(cx.listener({
            let sha = sha.clone();
            move |this, _, _, cx| this.copy(sha.clone(), cx)
        }));
        let body: Div = match &self.detail {
            None => self.small().child("Reading…"),
            Some(detail) => {
                let commit = &detail.commit;
                let files = detail.files.iter().take(12).map(|file| {
                    let counts = match (file.added, file.removed) {
                        (Some(added), Some(removed)) => format!("+{added} −{removed}"),
                        _ => String::new(),
                    };
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_none()
                                .w(px(12.0))
                                .text_color(theme.text3)
                                .child(file.kind.letter()),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(file.path.clone()))
                        .child(div().flex_none().text_color(theme.text3).child(counts))
                });
                let more = detail.files.len().checked_sub(12).filter(|it| *it > 0);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .debug_selector(|| "the commit's subject".into())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(commit.subject.clone()),
                    )
                    .child(self.small().child(format!(
                        "{} · {} · {}",
                        commit.short, commit.author, commit.relative
                    )))
                    .when(!commit.body.trim().is_empty(), |it| {
                        let body: String =
                            commit.body.trim().lines().take(6).collect::<Vec<_>>().join("\n");
                        it.child(self.small().child(body))
                    })
                    .child(self.small().child(format!(
                        "{} files  +{} −{}",
                        detail.files.len(),
                        detail.added(),
                        detail.removed()
                    )))
                    .children(files)
                    .children(more.map(|it| self.small().child(format!("and {it} more"))))
            }
        };
        Some(
            div()
                .id("the commit")
                .debug_selector(|| "the commit".into())
                .flex_none()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .border_t_1()
                .border_color(theme.menu_edge)
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().flex_1())
                        .child(copy)
                        .child(review)
                        .child(close),
                )
                .children(self.edits(&sha, cx))
                .child(body),
        )
    }

    fn empty(&self) -> Option<&'static str> {
        if self.front.is_none() {
            return Some("No checkout: the tab in front is in no folder.");
        }
        match self.overview {
            Some(None) => Some("The tab’s folder isn’t in a git repository."),
            _ => None,
        }
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() as isize - 1;
        let mut at = self.marked.map_or(if by > 0 { -1 } else { last + 1 }, |it| it as isize);
        loop {
            at += by;
            if at < 0 || at > last {
                return;
            }
            if !matches!(self.rows[at as usize], Row::Note(..)) {
                break;
            }
        }
        let at = at as usize;
        self.marked = Some(at);
        self.scroll.scroll_to_item(at, gpui::ScrollStrategy::Center);
        if let Row::Commit(index) = self.rows[at]
            && let Some(sha) =
                self.history().and_then(|it| it.commits.get(index)).map(|it| it.sha.clone())
        {
            self.select(&sha, cx);
        }
        cx.notify();
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.marked.and_then(|it| self.rows.get(it)).cloned() else { return };
        match row {
            Row::Header(section) => self.toggle(section, cx),
            Row::Commit(index) => {
                if let Some(sha) =
                    self.history().and_then(|it| it.commits.get(index)).map(|it| it.sha.clone())
                {
                    self.review(&sha, window, cx);
                }
            }
            Row::Older => self.older(cx),
            Row::Branch(node) => match node.branch {
                Some(branch) => self.check_out(&branch, cx),
                None => self.toggle_folder(&node.id, cx),
            },
            _ => {}
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.walk(1, cx),
            "k" | "up" => self.walk(-1, cx),
            "enter" => self.enter(window, cx),
            "/" if self.is_open(Section::Branches) => self.focus_query(window, cx),
            "escape" if self.selected.is_some() => self.deselect(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for OvergitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let empty =
            self.empty().map(|it| div().px(px(14.0)).py(px(8.0)).text_color(theme.text3).child(it));
        let repository = matches!(self.overview, Some(Some(_)));
        let list = repository.then(|| {
            uniform_list("overgit rows", self.rows.len(), cx.processor(Self::rows))
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .px(px(4.0))
        });
        div()
            .id("overgit")
            .debug_selector(|| "overgit".into())
            .key_context("Overgit")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .font_weight(FontWeight::NORMAL)
            .child(self.header(cx))
            .children(self.overview(cx))
            .children(repository.then(|| self.filter()).flatten())
            .children(empty)
            .children(list)
            .children(self.detail(cx))
    }
}
