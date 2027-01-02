//! The sheet drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, IntoElement, Render, SharedString, Window,
    div, prelude::*, px,
};
use overterm_field::Field;
use overterm_tasks::fields::Note;
use overterm_window::{color, push, status, tick, tip};

use crate::NewTask;

/// So many branches are listed; the others are found by typing.
const LISTED: usize = 60;

impl NewTask {
    pub(crate) fn boxed(&self, id: &'static str, field: &Entity<Field>) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(move || id.into())
            .flex_1()
            .min_w_0()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .child(field.clone())
    }

    pub(crate) fn row(&self, label: impl Into<SharedString>, content: Vec<AnyElement>) -> Div {
        let label = label.into();
        let label = div().flex_none().w(px(84.0)).pt(px(5.0)).child(label);
        let content = div().flex_1().min_w_0().flex().flex_col().gap(px(5.0)).children(content);
        let label = label.text_color(self.theme.text2);
        div().flex().flex_none().gap(px(10.0)).child(label).child(content)
    }

    /// A line under something, all of it however long it is.
    pub(crate) fn line(&self, words: impl Into<SharedString>, is_problem: bool) -> Div {
        let tone = if is_problem { self.theme.orange_text } else { self.theme.text3 };
        div().text_size(px(11.0)).text_color(tone).child(words.into())
    }

    fn note(&self, note: Option<Note>) -> Option<AnyElement> {
        note.map(|it| self.line(it.text, it.is_problem).into_any_element())
    }

    fn from(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let lists = push("Branches", false, theme).debug_selector(|| "branches".into()).on_click(
            cx.listener(|this, _, _, cx| {
                this.lists_branches = !this.lists_branches;
                cx.notify();
            }),
        );
        let line = div().flex().items_center().gap(px(6.0));
        let line = line.child(self.boxed("from", &self.base)).child(lists);
        let list = self.lists_branches.then(|| self.branch_list(cx));
        let is_there = self.is_there(&self.typed(&self.branch, cx));
        let behind = self.behind.as_ref().filter(|_| !is_there);
        let behind = behind.and_then(|it| Some((it.note()?, it.upstream.clone())));
        let behind = behind.map(|(note, upstream)| {
            let is_fetching = self.fetching.is_some();
            let use_it = push(format!("Use {upstream}"), false, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.begin_at(&upstream, cx)));
            let fetch = push(if is_fetching { "Fetching…" } else { "Fetch" }, false, theme)
                .on_click(cx.listener(|this, _, _, cx| this.fetch(cx)));
            let said = self.line(note, false).flex_1().min_w_0();
            div().flex().items_center().gap(px(6.0)).child(said).child(fetch).child(use_it)
        });
        let content = [Some(line.into_any_element()), list, self.note(self.base_note(cx))];
        let content =
            content.into_iter().flatten().chain(behind.map(IntoElement::into_any_element));
        self.row("From", content.collect()).into_any_element()
    }

    fn branch_list(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(branches) = &self.branches else {
            return self.line("Reading the branches…", false).into_any_element();
        };
        let typed = self.typed(&self.base, cx).to_lowercase();
        let all = || branches.local.iter().chain(&branches.remote);
        // One that is one's whole name is where you are, and hides none of the others.
        let is_one = typed.is_empty() || all().any(|it| it.to_lowercase() == typed);
        let found = all().filter(|it| is_one || it.to_lowercase().contains(&typed));
        let lines = found.take(LISTED).enumerate().map(|(at, name)| {
            let (named, hovered) = (name.clone(), theme.row_hovered);
            div()
                .id(("a branch", at))
                .role(Role::ListBoxOption)
                .aria_label(name.clone())
                .flex_none()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .hover(move |it| it.bg(hovered))
                .debug_selector(|| format!("branch {name}"))
                .child(div().truncate().child(name.clone()))
                .on_click(cx.listener(move |this, _, _, cx| this.begin_at(&named, cx)))
        });
        let lines: Vec<_> = lines.collect();
        if lines.is_empty() {
            return self.line("No branch is called so.", false).into_any_element();
        }
        div()
            .id("branches of it")
            .role(Role::ListBox)
            .flex()
            .flex_col()
            .max_h(px(140.0))
            .overflow_y_scroll()
            .children(lines)
            .into_any_element()
    }

    fn agents(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let all = self.offer.agents.iter().map(|it| Some(it.0)).chain([None]);
        let choices = all.map(|agent| {
            let name = agent.map_or("Shell only", |it| it.name());
            let is_missing = agent.is_some_and(|it| self.missing.contains(&it));
            let words = if is_missing { format!("{name} (not found)") } else { name.to_owned() };
            push(words, self.agent == agent, theme)
                .debug_selector(move || format!("start {name}"))
                .aria_selected(self.agent == agent)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.agent = agent;
                    cx.notify();
                }))
        });
        let choices = div().flex().flex_wrap().gap(px(6.0)).children(choices);
        self.row("Start", vec![choices.into_any_element()]).into_any_element()
    }

    /// Only where this computer can hold the agent, and why not where it can't.
    fn isolation(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.trying.is_on {
            return self.isolates_several(cx);
        }
        let agent = self.agent?;
        let content = match self.refusal() {
            Some(why) => {
                let help = why.help.as_ref().map(|it| format!(" {it}")).unwrap_or_default();
                self.line(format!("Not here: {}.{help}", why.why), false).pt(px(6.0))
            }
            None => {
                let words = format!("Run {} in its own sandbox", agent.product());
                let more = "Its commands reach neither your credentials nor the other worktrees.";
                let more = self.line(more, false).pl(px(22.0));
                let box_ = tick("isolation", words, None, self.is_isolated, &self.theme)
                    .debug_selector(|| "isolation".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.is_isolated = !this.is_isolated;
                        this.contained.is_on &= !this.is_isolated;
                        cx.notify();
                    }));
                div().pt(px(4.0)).child(box_).child(more)
            }
        };
        Some(self.row("Isolation", vec![content.into_any_element()]).into_any_element())
    }

    pub(crate) fn repository_name(&self) -> String {
        let name = self.offer.repository.file_name();
        name.map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn setup_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let name = self.repository_name();
        let copies = "Files that git doesn’t have, copied into the worktree and never read.";
        let copies = vec![
            self.boxed("copy", &self.copy).into_any_element(),
            self.line(copies, false).into_any_element(),
        ];
        let mut runs = vec![self.boxed("command", &self.command).into_any_element()];
        if self.typed(&self.command, cx).is_empty() {
            let when = format!("Typed in the task’s tab {}.", self.when_it_runs());
            runs.push(self.line(when, false).into_any_element());
        }
        let heading = div().pt(px(4.0)).font_weight(FontWeight::SEMIBOLD);
        let heading = heading.child(format!("Setup for {name}"));
        let clones = (self.offer.disk.is_some() && !self.trying.is_on).then(|| {
            let words = format!("Clone dependencies from {name}");
            let clones = tick("clones", words, None, self.clones, &self.theme)
                .debug_selector(|| "clones".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clones = !this.clones;
                    cx.notify();
                }));
            self.row("", vec![clones.into_any_element()]).into_any_element()
        });
        [heading.into_any_element(), self.row("Copy", copies).into_any_element()]
            .into_iter()
            .chain(clones)
            .chain([self.row("Then run", runs).into_any_element()])
            .chain([self.port_rows(cx)])
            .collect()
    }

    fn when_it_runs(&self) -> String {
        match self.whom() {
            Some(whom) => {
                format!("before {whom} starts, which starts only if this succeeds")
            }
            None => "once its shell is there".to_owned(),
        }
    }

    /// The command, all of it: its field shows only what fits. It is beside Create and never
    /// scrolled away, so that nobody runs what wasn't in sight.
    fn what_runs(&self, cx: &App) -> Option<AnyElement> {
        let command = Some(self.typed(&self.command, cx)).filter(|it| !it.is_empty())?;
        let words = format!("This runs in the worktree {}:", self.when_it_runs());
        let line = div()
            .id("what runs")
            .debug_selector(|| "what runs".into())
            .max_h(px(110.0))
            .overflow_y_scroll()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(self.theme.icon)
            .child(command);
        let both = div().flex().flex_none().flex_col().gap(px(4.0));
        Some(both.child(self.line(words, false)).child(line).into_any_element())
    }

    /// Where it goes, and what is made there.
    fn outcome(&self, cx: &App) -> Option<AnyElement> {
        let branch = self.typed(&self.branch, cx);
        if branch.is_empty() || self.branch_note(cx).is_some_and(|it| it.is_problem) {
            return None;
        }
        let agents = &self.trying.agents;
        let (branch, more) = match (self.trying.is_on, agents.first()) {
            (true, Some(first)) => {
                (format!("{branch}-{}", first.command()), format!(" + {} more", agents.len() - 1))
            }
            _ => (branch, String::new()),
        };
        let path = self.offer.location.worktree(&self.offer.repository, &branch);
        let words = format!("Worktree: {}{more}", path.display());
        Some(self.line(words, false).into_any_element())
    }
}

impl Render for NewTask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, size, lacks) = (self.theme, window.viewport_size(), self.lacks(cx));
        let is_busy = self.step.is_some() || self.is_made;
        let cancel = push("Cancel", false, &theme)
            .debug_selector(|| "cancel".into())
            .when(is_busy, |it| it.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        let words = if is_busy { "Creating…" } else { "Create" };
        let create = push(words, lacks.is_none() && !is_busy, &theme)
            .debug_selector(|| "create".into())
            .when(lacks.is_some() || is_busy, |it| it.opacity(0.5))
            .when_some(lacks.filter(|_| !is_busy), |it, lacks| it.tooltip(tip(lacks, &theme)))
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        let branch = vec![self.boxed("branch", &self.branch).into_any_element()];
        let branch = branch.into_iter().chain(self.note(self.branch_note(cx))).collect();
        let text = self.whom().map(|whom| {
            let label = format!("What {whom} should do");
            let is_offered =
                self.brief.as_deref().is_some_and(|it| it != self.text.read(cx).text());
            let brief = is_offered.then(|| {
                let says = "What is under the note’s heading “Brief”, or all of it, to be edited \
                            before it is sent";
                let take = push("Start from the Branch Note", false, &theme)
                    .debug_selector(|| "from the note".into())
                    .tooltip(tip(says, &theme))
                    .on_click(cx.listener(|this, _, _, cx| this.take_brief(cx)));
                let line = div().flex().items_center().gap(px(8.0));
                line.child(self.line("This branch has a note.", false)).child(take)
            });
            let text = self.text_rows(whom, cx).into_iter();
            let brief = brief.map(IntoElement::into_any_element);
            self.row(label, text.chain(brief).collect())
        });
        let arguments = self.agent.filter(|_| !self.trying.is_on).map(|agent| {
            let words =
                format!("After those that {} has in Settings, for this task.", agent.name());
            let field = self.boxed("arguments", &self.arguments).into_any_element();
            self.row("Arguments", vec![field, self.line(words, false).into_any_element()])
        });
        let content = div()
            .id("what it is made of")
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .overflow_y_scroll()
            .children(self.preset_row(cx))
            .child(self.row("Branch", branch))
            .child(self.from(cx))
            .children((!self.trying.is_on).then(|| self.agents(cx)))
            .child(self.try_rows(cx))
            // Above what is seldom touched: in a low window the rest is scrolled to.
            .children(text)
            .children(self.isolation(cx))
            .children(self.container_row(cx))
            .children(self.weaker_note(cx))
            .children(arguments)
            .children(self.context_row(cx))
            .children(self.layout_row(cx))
            .children(self.setup_rows(cx))
            .children(self.setup_problem(cx).map(|it| self.line(it, true)))
            .child(self.keeping_row(cx));
        let said = match (&self.step, &self.error) {
            (Some(step), _) => Some(self.line(step.words(), false)),
            (None, Some(error)) => {
                let red = color(status::FAILED);
                let lines = error.lines().map(|it| div().child(it.to_owned()));
                Some(div().debug_selector(|| "error".into()).text_color(red).children(lines))
            }
            (None, None) => None,
        };
        let title = div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).child("New Task");
        let about = self.line("A worktree on its own branch, with a tab in it.", false);
        div()
            .id("new task")
            .debug_selector(|| "new task".into())
            .role(Role::Dialog)
            .aria_label("New Task")
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .w(px(560.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(64.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(div().flex_none().child(title).child(about).children(self.proposal_note()))
            .child(content)
            .children(self.what_runs(cx))
            .children(self.outcome(cx).map(|it| div().flex_none().child(it)))
            .children(said.map(gpui::Styled::flex_none))
            .child(div().flex().flex_none().justify_end().gap(px(8.0)).child(cancel).child(create))
    }
}
