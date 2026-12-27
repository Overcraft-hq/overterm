//! How tests went, run by run, as terraform says it on the way.

use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform::stream::{Message, Status, Tally, TestMessage};

/// So many runs are listed, and so many of what was wrong.
const RUNS: usize = 5_000;
const DIAGNOSTICS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub runs: Vec<TestedRun>,
    pub diagnostics: Vec<Wrong>,
    /// So many more were wrong.
    pub more: usize,
    pub tally: Option<Tally>,
    /// What wasn't taken away, by address.
    pub left: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestedRun {
    pub file: String,
    pub name: String,
    /// `None` while it isn't done.
    pub status: Option<Status>,
}

/// Something that was found wrong, in a run or beside them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub file: Option<String>,
    pub run: Option<String>,
    pub diagnostic: Diagnostic,
}

impl Report {
    pub(crate) fn hear(&mut self, message: &Message) {
        let wrong = |file: &Option<String>, run: &Option<String>, diagnostic: &Diagnostic| Wrong {
            file: file.clone(),
            run: run.clone(),
            diagnostic: diagnostic.clone(),
        };
        match message {
            Message::Test(TestMessage::Found(files)) => {
                let runs = files.iter().flat_map(|(file, runs)| {
                    let run = |name: &String| (file.clone(), name.clone());
                    runs.iter().map(run).collect::<Vec<_>>()
                });
                self.runs = runs
                    .take(RUNS)
                    .map(|(file, name)| TestedRun { file, name, status: None })
                    .collect();
            }
            Message::Test(TestMessage::Run { path, run, status, .. }) => {
                let status = status.filter(|status| *status != Status::Pending);
                let is_it = |one: &TestedRun| one.file == *path && one.name == *run;
                match self.runs.iter().position(is_it) {
                    Some(at) => self.runs[at].status = status.or(self.runs[at].status),
                    None if self.runs.len() < RUNS => {
                        let (file, name) = (path.clone(), run.clone());
                        self.runs.push(TestedRun { file, name, status });
                    }
                    None => {}
                }
            }
            Message::Test(TestMessage::Diagnostic { path, run, diagnostic }) => {
                self.add(wrong(path, run, diagnostic));
            }
            Message::Diagnostic(diagnostic) => self.add(wrong(&None, &None, diagnostic)),
            Message::Test(TestMessage::Summary(tally)) => self.tally = Some(tally.clone()),
            Message::Test(TestMessage::Left(left)) => self.left.extend(left.iter().cloned()),
            _ => {}
        }
    }

    fn add(&mut self, wrong: Wrong) {
        match self.diagnostics.len() < DIAGNOSTICS {
            true => self.diagnostics.push(wrong),
            false => self.more += 1,
        }
    }

    /// How many of its runs are done.
    pub fn done(&self) -> usize {
        self.runs.iter().filter(|run| run.status.is_some()).count()
    }
}
