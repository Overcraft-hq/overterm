//! A collection's requests run one after another (Swift's `APIRunner`):
//! each time round the list, a delay between them, stopped at the first
//! failure when asked, `bru.setNextRequest` jumping within the same round,
//! a ceiling on steps since a jump can go round in a circle. Running one
//! request is the caller's — a file read, a WebSocket left for its tab, gRPC
//! called as gRPC — so the loop is the same wherever it runs.

use std::path::{Path, PathBuf};

use overterm_api::collection::{Collection, Item};

use crate::execution::RunResult;

/// How a run goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub stop_at_first_failure: bool,
    /// Milliseconds between one request's end and the next's start.
    pub delay: u64,
    pub iterations: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { stop_at_first_failure: false, delay: 0, iterations: 1 }
    }
}

pub const MAX_ITERATIONS: i64 = 100;
pub const MAX_DELAY: i64 = 60_000;
/// A ceiling on steps a time round the list.
pub const MAX_STEPS: usize = 1000;

impl Options {
    /// Within its bounds, from what a person or an agent asked.
    pub fn bounded(stop_at_first_failure: bool, delay: i64, iterations: i64) -> Options {
        Options {
            stop_at_first_failure,
            delay: delay.clamp(0, MAX_DELAY) as u64,
            iterations: iterations.clamp(1, MAX_ITERATIONS) as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
    Done,
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub method: String,
    /// Where it sits, for the row: "Users / Admin".
    pub folder: String,
    pub state: State,
    pub result: Option<RunResult>,
    /// Which time round the list it is, from 1.
    pub iteration: usize,
}

impl Entry {
    pub fn passed(&self) -> bool {
        self.result.as_ref().is_some_and(RunResult::succeeded)
    }
}

/// A run's list and where it ended.
#[derive(Clone, Debug, Default)]
pub struct Runner {
    pub entries: Vec<Entry>,
    pub options: Options,
    /// Why the run ended before its list did: "Stopped at the first failure".
    pub end_note: Option<String>,
}

/// A folder's label: its folder.bru's name, else the folder's.
fn folder_label(path: &Path, collection: &Collection) -> String {
    collection
        .folders_containing(path)
        .iter()
        .map(|folder| {
            Collection::folder_file(folder)
                .map(|it| it.name())
                .filter(|it| !it.is_empty())
                .unwrap_or_else(|| {
                    folder
                        .file_name()
                        .map(|it| it.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

impl Runner {
    /// The list for `items` (requests, folders), every request once a time round.
    pub fn new(items: &[&Item], collection: &Collection, options: Options) -> Runner {
        let requests: Vec<&Item> = items.iter().flat_map(|it| it.all_requests()).collect();
        let entries = (1..=options.iterations)
            .flat_map(|iteration| {
                requests.iter().map(move |item| Entry {
                    path: item.path.clone(),
                    name: item.name.clone(),
                    method: item.method.clone().unwrap_or_else(|| "GET".into()),
                    folder: folder_label(&item.path, collection),
                    state: State::Waiting,
                    result: None,
                    iteration,
                })
            })
            .collect();
        Runner { entries, options, end_note: None }
    }

    /// Runs the list: `execute` runs one request, `wait` sleeps between them,
    /// `cancelled` says when to stop. `progress` sees each entry as it changes.
    pub fn run(
        &mut self,
        execute: &mut dyn FnMut(&Entry) -> RunResult,
        wait: &mut dyn FnMut(u64),
        cancelled: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(&Entry),
    ) {
        let mut index = 0;
        let mut steps = 0;
        while index < self.entries.len()
            && steps < MAX_STEPS * self.options.iterations
            && !cancelled()
        {
            if steps > 0 && self.options.delay > 0 {
                wait(self.options.delay);
                if cancelled() {
                    break;
                }
            }
            steps += 1;
            self.entries[index].state = State::Running;
            progress(&self.entries[index]);
            let result = execute(&self.entries[index]);
            if cancelled() {
                break;
            }
            let entry = &mut self.entries[index];
            entry.state = if result.skipped { State::Skipped } else { State::Done };
            let (stop, skipped, next) = (result.stop, result.skipped, result.next_request.clone());
            entry.result = Some(result);
            progress(entry);
            if stop {
                break;
            }
            if self.options.stop_at_first_failure && !skipped && !self.entries[index].passed() {
                self.end_note = Some("Stopped at the first failure".into());
                break;
            }
            // setNextRequest jumps within the same time round the list.
            let round = self.entries[index].iteration;
            let target = next.and_then(|name| {
                self.entries.iter().position(|it| it.name == name && it.iteration == round)
            });
            match target {
                Some(target) => {
                    // A request visited again shows its latest run.
                    self.entries[target].state = State::Waiting;
                    index = target;
                }
                None => index += 1,
            }
        }
        for entry in &mut self.entries {
            if entry.state == State::Running {
                entry.state = State::Waiting;
            }
        }
    }

    pub fn done(&self) -> usize {
        self.entries.iter().filter(|it| matches!(it.state, State::Done | State::Skipped)).count()
    }

    pub fn passed(&self) -> usize {
        self.entries.iter().filter(|it| it.passed()).count()
    }

    pub fn failed(&self) -> usize {
        self.entries.iter().filter(|it| it.state == State::Done && !it.passed()).count()
    }

    pub fn tests_passed(&self) -> usize {
        self.entries.iter().filter_map(|it| it.result.as_ref()).map(RunResult::passed).sum()
    }

    pub fn tests_total(&self) -> usize {
        self.entries.iter().filter_map(|it| it.result.as_ref()).map(|it| it.tests.len()).sum()
    }
}

/// A word quoted for a shell: `'it'\''s'`.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The command that runs the same thing under bru, from the collection's folder.
pub fn bru_command(items: &[(&Path, bool)], root: &Path, environment: Option<&str>) -> String {
    let root = overterm_api::secrets::standardized(root);
    let targets: Vec<String> = items
        .iter()
        .filter_map(|(path, _)| {
            let path = overterm_api::secrets::standardized(path);
            if path == root {
                return None;
            }
            let inside = Path::new(&path).strip_prefix(&root).ok()?;
            // With slashes on Windows too: the same command everywhere.
            let names: Vec<_> = inside.iter().map(|it| it.to_string_lossy()).collect();
            Some(quote(&names.join("/")))
        })
        .collect();
    let mut command = "bru run".to_owned();
    if !targets.is_empty() {
        command.push(' ');
        command.push_str(&targets.join(" "));
    }
    if items.iter().any(|(_, folder)| *folder) {
        command.push_str(" -r");
    }
    if let Some(environment) = environment {
        command.push_str(&format!(" --env {}", quote(environment)));
    }
    command
}
