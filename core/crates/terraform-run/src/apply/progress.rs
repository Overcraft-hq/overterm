//! How far an apply is, address by address.

use std::collections::{HashMap, VecDeque};
use std::time::SystemTime;

use overterm_terraform::diagnostic::{Diagnostic, Severity};
use overterm_terraform::plan::{Action, Plan};
use overterm_terraform::stream::{Counts, Message, Step};

/// So many lines of the log are kept, and so many of what a program says for one address.
const LINES: usize = 2_000;
const OUTPUT: usize = 40;
const DIAGNOSTICS: usize = 200;

#[derive(Clone, Debug)]
pub struct Progress {
    /// What goes or is replaced first, then as the plan has them. Without the plan, as they
    /// come.
    pub rows: Vec<Row>,
    /// All that it has said, the last lines.
    pub log: VecDeque<String>,
    /// So many lines before those.
    pub older: usize,
    /// Errors that are about no address, and warnings.
    pub diagnostics: Vec<Diagnostic>,
    /// Its own words for what it did, at its end.
    pub counts: Option<Counts>,
    /// So many lines may have a secret in them, and aren't shown.
    pub held_back: usize,
    pub last_heard: SystemTime,
    index: HashMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub address: String,
    /// `None` where only its output was heard of.
    pub action: Option<Action>,
    pub state: State,
    /// A replacement is two steps.
    pub steps: u8,
    pub done: u8,
    pub seconds: Option<usize>,
    /// What its provisioners say, the last lines.
    pub output: VecDeque<String>,
    pub error: Option<Diagnostic>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
    Done,
    Failed,
}

impl Progress {
    /// Of `plan`, or of one that is gone.
    pub(crate) fn of(plan: Option<&Plan>) -> Self {
        let mut progress = Self {
            rows: Vec::new(),
            log: VecDeque::new(),
            older: 0,
            diagnostics: Vec::new(),
            counts: None,
            held_back: 0,
            last_heard: SystemTime::now(),
            index: HashMap::new(),
        };
        let does = |action: Action| !matches!(action, Action::None | Action::Read);
        let changes = plan.iter().flat_map(|plan| &plan.changes).filter(|one| does(one.action));
        let (risky, others): (Vec<_>, Vec<_>) = changes.partition(|one| one.action.is_risky());
        for change in risky.into_iter().chain(others) {
            let row = progress.row(&change.address);
            row.action = Some(change.action);
            row.steps = if change.action.is_replace() { 2 } else { 1 };
        }
        progress
    }

    pub(crate) fn hear(&mut self, message: &Message) {
        self.last_heard = SystemTime::now();
        match message {
            Message::Apply { address, action, step, seconds } => {
                let row = self.row(address);
                row.name(action);
                row.seconds = seconds.or(row.seconds);
                match step {
                    Step::Start | Step::Progress if row.state != State::Failed => {
                        row.state = State::Running;
                    }
                    Step::Start | Step::Progress => {}
                    Step::Complete => {
                        row.done = row.done.saturating_add(1);
                        let is_done = row.done >= row.steps;
                        if row.state != State::Failed {
                            row.state = if is_done { State::Done } else { State::Running };
                        }
                    }
                    Step::Errored => row.state = State::Failed,
                }
            }
            Message::Provision { address, step, output, .. } => {
                let row = self.row(address);
                if let Some(output) = output {
                    push(&mut row.output, output.clone(), OUTPUT);
                }
                if *step == Step::Errored {
                    row.state = State::Failed;
                }
            }
            Message::Summary(counts) if counts.operation != "plan" => {
                self.counts = Some(counts.clone());
            }
            Message::Diagnostic(diagnostic) => match &diagnostic.address {
                Some(address) if diagnostic.severity == Severity::Error => {
                    let row = self.row(address);
                    row.state = State::Failed;
                    row.error = Some(diagnostic.clone());
                }
                _ if self.diagnostics.len() < DIAGNOSTICS => {
                    self.diagnostics.push(diagnostic.clone());
                }
                _ => {}
            },
            _ => {}
        }
        self.older += push(&mut self.log, message.said().into_owned(), LINES);
    }

    fn row(&mut self, address: &str) -> &mut Row {
        let at = match self.index.get(address) {
            Some(at) => *at,
            None => {
                self.index.insert(address.to_owned(), self.rows.len());
                self.rows.push(Row {
                    address: address.to_owned(),
                    action: None,
                    state: State::Waiting,
                    steps: 1,
                    done: 0,
                    seconds: None,
                    output: VecDeque::new(),
                    error: None,
                });
                self.rows.len() - 1
            }
        };
        &mut self.rows[at]
    }

    pub fn count(&self, state: State) -> usize {
        self.rows.iter().filter(|row| row.state == state).count()
    }
}

impl Row {
    /// What it does, where no plan has said so. A second action makes it a replacement.
    fn name(&mut self, action: &str) {
        let action = match action {
            "create" => Action::Create,
            "delete" => Action::Delete,
            "update" => Action::Update,
            _ => return,
        };
        self.action = Some(match self.action {
            None => action,
            Some(Action::Delete) if action == Action::Create => Action::DeleteThenCreate,
            Some(Action::Create) if action == Action::Delete => Action::CreateThenDelete,
            Some(before) => before,
        });
        if self.action.is_some_and(Action::is_replace) {
            self.steps = 2;
        }
    }
}

/// How many went for it.
fn push(lines: &mut VecDeque<String>, line: String, most: usize) -> usize {
    lines.push_back(line);
    let more = lines.len().saturating_sub(most);
    lines.drain(..more);
    more
}

#[cfg(test)]
mod tests {
    use overterm_terraform::hidden::Hidden;
    use overterm_terraform::stream::Lines;

    use super::*;

    fn hear(progress: &mut Progress, lines: &[&str]) {
        let read = Lines::new(&Hidden::default());
        lines.iter().for_each(|line| progress.hear(&read.read(line.as_bytes())));
    }

    fn step(kind: &str, address: &str, action: &str) -> String {
        format!(
            r#"{{"type":"apply_{kind}","hook":{{"resource":{{"addr":"{address}"}},"action":"{action}","elapsed_seconds":3}}}}"#
        )
    }

    #[test]
    fn a_replacement_is_done_after_its_second_step() {
        let mut progress = Progress::of(None);
        let steps = [("start", "delete"), ("complete", "delete"), ("start", "create")];
        let steps = steps.map(|(kind, action)| step(kind, "acme_disk.a", action));
        hear(&mut progress, &steps.each_ref().map(String::as_str));
        let row = &progress.rows[0];
        assert_eq!((row.action, row.state), (Some(Action::DeleteThenCreate), State::Running));
        hear(&mut progress, &[&step("complete", "acme_disk.a", "create")]);
        assert_eq!((progress.rows[0].state, progress.rows[0].seconds), (State::Done, Some(3)));
    }

    #[test]
    fn an_error_stays_whatever_comes_after() {
        let mut progress = Progress::of(None);
        let error = r#"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"No room","detail":"","address":"acme_disk.a"}}"#;
        hear(&mut progress, &[error, &step("complete", "acme_disk.a", "create")]);
        let row = &progress.rows[0];
        assert_eq!((row.state, &*row.error.as_ref().unwrap().summary), (State::Failed, "No room"));
        assert_eq!((progress.count(State::Failed), progress.diagnostics.len()), (1, 0));
    }

    #[test]
    fn a_long_log_keeps_its_end() {
        let mut progress = Progress::of(None);
        (0..LINES + 5).for_each(|at| hear(&mut progress, &[&at.to_string()]));
        assert_eq!((progress.log.len(), progress.older, &*progress.log[0]), (LINES, 5, "5"));
    }
}
