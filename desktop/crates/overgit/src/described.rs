//! The panel as text, for a scenario (`Panel::nodes`): the branch, the
//! sections, the commits, the stacks, the commit opened and its verbs, what
//! was said; and a node pressed, as a click on it would. Never a secret: a
//! commit's subject and a branch's name are the repository's own words.

use gpui::{Context, Window};
use overterm_git::history::HistoryEdit;
use overterm_window::Node;

use crate::editing;
use crate::panel::OvergitPanel;
use crate::section::{Row, Section};

impl OvergitPanel {
    pub fn nodes(&self) -> Vec<Node> {
        let mut nodes = Vec::new();
        if let Some(branch) = self.current_branch() {
            nodes.push(Node::new("text").id("overgit.branch").text(branch));
        }
        for row in &self.rows {
            nodes.extend(self.row_node(row));
        }
        nodes.extend(self.detail_nodes());
        if let Some(rewording) = &self.rewording {
            nodes.push(Node::new("field").id("overgit.reword").text(&rewording.plan.asked.0));
        }
        if let Some(said) = &self.said {
            nodes.push(Node::new("text").id("overgit.said").text(said));
        }
        if let Some(failed) = &self.failed {
            nodes.push(Node::new("text").id("overgit.failed").text(failed));
        }
        nodes
    }

    fn row_node(&self, row: &Row) -> Option<Node> {
        Some(match row {
            Row::Header(section) => {
                let node = Node::new("row").id(&format!("overgit.section.{}", section.id()));
                let node = node.text(section.title());
                if self.is_open(*section) { node.state("open") } else { node }
            }
            Row::Commit(index) => {
                let commit = self.history()?.commits.get(*index)?;
                let node = Node::new("row").id(&format!("overgit.commit.{}", commit.short));
                let node = node.text(&commit.subject);
                match self.selected.as_deref() == Some(commit.sha.as_str()) {
                    true => node.state("selected"),
                    false => node,
                }
            }
            Row::Stack(index) => {
                let stack = self.sections.stacks.get(*index)?;
                let words = format!("on {} · {} branches", stack.trunk, stack.rows.len());
                let id = format!("overgit.stack.{index}");
                let mut node = Node::new("row").id(&id).text(&words);
                if stack.needs_restack() {
                    node = node
                        .child(Node::new("button").id(&format!("{id}.restack")).text("Restack"));
                }
                node.child(Node::new("button").id(&format!("{id}.push")).text("Push"))
            }
            Row::StackBranch(index, at) => {
                let row = self.sections.stacks.get(*index)?.rows.get(*at)?;
                let id = format!("overgit.stackbranch.{}", row.branch);
                let node = Node::new("row").id(&id).text(&row.branch);
                if row.needs_restack { node.state("needs-restack") } else { node }
            }
            Row::Pull(index) => {
                let pull = self.sections.pulls.as_ref()?.as_ref().ok()?.get(*index)?;
                let id = format!("overgit.pull.{}", pull.number);
                Node::new("row").id(&id).text(&format!("#{} {}", pull.number, pull.title))
            }
            _ => return None,
        })
    }

    /// The commit opened, and the edits it is offered.
    fn detail_nodes(&self) -> Vec<Node> {
        let Some(sha) = self.selected.as_deref() else { return Vec::new() };
        let Some(commit) = self.history().and_then(|it| it.commits.iter().find(|c| c.sha == sha))
        else {
            return Vec::new();
        };
        let mut nodes = vec![Node::new("text").id("overgit.detail").text(&commit.subject)];
        let has_branch = self.current_branch().is_some();
        let line = self.branch_line();
        if let Some((squashes, older)) = editing::offers(commit, &line, has_branch) {
            let mut verbs = vec![("reword", "Reword…"), ("drop", "Drop…")];
            if squashes {
                verbs.push(("squash", "Squash into Parent…"));
            }
            if !older.is_empty() {
                verbs.push(("fixup", "Fix Up into Parent…"));
            }
            for (id, words) in verbs {
                nodes.push(Node::new("button").id(&format!("overgit.edit.{id}")).text(words));
            }
        }
        nodes
    }

    /// One of [`Self::nodes`] pressed; None when none of them has that id.
    pub fn press(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let rest = id.strip_prefix("overgit.")?;
        if let Some(section) = rest.strip_prefix("section.") {
            let section = Section::of_id(section)?;
            self.toggle(section, cx);
            return Some(Ok(()));
        }
        if let Some(short) = rest.strip_prefix("commit.") {
            let commit = self.history()?.commits.iter().find(|it| it.short == short)?;
            let sha = commit.sha.clone();
            self.select(&sha, cx);
            return Some(Ok(()));
        }
        if let Some(number) = rest.strip_prefix("pull.") {
            let number: i64 = number.parse().ok()?;
            let is_listed = self.sections.pulls.as_ref()?.as_ref().ok()?;
            is_listed.iter().find(|it| it.number == number)?;
            self.open_pull(number, window, cx);
            return Some(Ok(()));
        }
        if let Some(stack) = rest.strip_prefix("stack.") {
            let (index, verb) = stack.split_once('.')?;
            let stack = self.sections.stacks.get(index.parse::<usize>().ok()?)?.clone();
            let restacks = match verb {
                "restack" => true,
                "push" => false,
                _ => return None,
            };
            // It reads the window, which is busy now.
            let this = cx.entity();
            window.defer(cx, move |window, cx| {
                this.update(cx, |it, cx| match restacks {
                    true => it.restack(&stack, window, cx),
                    false => it.push_stack(&stack, window, cx),
                });
            });
            return Some(Ok(()));
        }
        if let Some(verb) = rest.strip_prefix("edit.") {
            let sha = self.selected.clone()?;
            let commit = self.history()?.commits.iter().find(|it| it.sha == sha)?.clone();
            let edit = match verb {
                "reword" => HistoryEdit::Reword,
                "drop" => HistoryEdit::Drop,
                "squash" => HistoryEdit::SquashIntoParent,
                "fixup" => HistoryEdit::Fixup { into: commit.parents.first()?.clone() },
                _ => return None,
            };
            let this = cx.entity();
            window.defer(cx, move |window, cx| {
                this.update(cx, |it, cx| it.edit_history(commit, edit, window, cx));
            });
            return Some(Ok(()));
        }
        None
    }
}
