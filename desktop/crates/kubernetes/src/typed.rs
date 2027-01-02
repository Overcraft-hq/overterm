//! What a pane's bar says of a `kubectl` that somebody typed there, or started from there:
//! that it goes to a cluster which the person marked as production. A pane opened in a context
//! says that itself ([`crate::terminal`]).
//!
//! It is told of the lines by who has the panes, and reads the person's kubeconfigs only
//! while a line stands that leaves it to them, and only where a context is marked.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Context as Cx, Entity, EntityId, Task};
use overterm_kube::settings::{Class, ContextSettings};
use overterm_kube::typed::{Current, Goes, Typed};
use overterm_platform::process::Environment;
use overterm_platform::{Folder, Platform};
use overterm_window::{Word, WordIs};

use crate::clusters::Clusters;

/// Between two looks at the files that a line leaves it to: a `kubectx` elsewhere changes them.
const LOOKS: Duration = Duration::from_secs(3);

/// So many files that lines name are looked at, and no more.
const MOST: usize = 16;

/// The files that say where a line goes: `None`, those of a plain `kubectl`.
type Named = Option<OsString>;

#[derive(Default)]
pub struct Lines {
    of: HashMap<EntityId, Its>,
    /// The current context of each, as of the last look.
    current: HashMap<Named, Option<String>>,
    files: Arc<Mutex<Files>>,
    reading: Option<Task<()>>,
}

#[derive(Default)]
struct Its {
    /// Of the last line that its shell told of.
    line: Vec<Typed>,
    /// What runs there, as the last reading of the pane's programs had it.
    runs: Vec<Typed>,
}

/// Not for the interface's thread.
#[derive(Default)]
struct Files {
    environment: Option<Environment>,
    known: HashMap<Named, Current>,
}

impl Files {
    fn read(
        &mut self,
        platform: &Platform,
        wanted: Vec<Named>,
    ) -> (HashMap<Named, Option<String>>, Duration) {
        let environment = self.environment.get_or_insert_with(|| platform.environment());
        self.known.retain(|it, _| wanted.contains(it));
        let mut next = LOOKS;
        let read = wanted.into_iter().map(|named| {
            let new = || Current::new(platform, environment, named.as_ref());
            let (current, again) = self.known.entry(named.clone()).or_insert_with(new).read();
            next = next.min(again.unwrap_or(LOOKS));
            (named, current)
        });
        (read.collect(), next)
    }
}

/// What is known of the cluster that a line goes to.
enum Known<'a> {
    Production(&'a str),
    /// It has a mark that nobody can understand.
    Unclear(&'a str),
    /// The line doesn't say which it is.
    Untold,
}

impl Clusters {
    /// What is typed in `terminal` is told of from now on.
    pub fn hears_of<T: 'static>(&mut self, terminal: &Entity<T>, cx: &mut Cx<Self>) {
        let id = terminal.entity_id();
        self.lines.of.insert(id, Its::default());
        let gone = move |this: &mut Self, _: &mut T, _: &mut Cx<Self>| {
            this.lines.of.remove(&id);
        };
        cx.observe_release(terminal, gone).detach();
    }

    /// A line began there, typed in `folder`.
    pub fn line_began(&mut self, terminal: EntityId, line: &str, folder: &Path, cx: &mut Cx<Self>) {
        let line = Typed::of_line(line, Some(folder), &self.home());
        self.lines_are(terminal, |it| becomes(&mut it.line, line), cx);
    }

    /// The words of those that run there and may go to a cluster, as somebody read them.
    pub fn runs_there<'a>(
        &mut self,
        terminal: EntityId,
        programs: impl Iterator<Item = &'a str>,
        cx: &mut Cx<Self>,
    ) {
        let home = self.home();
        let runs: Vec<_> = programs.filter_map(|it| Typed::of_program(it, &home)).collect();
        self.lines_are(terminal, |it| becomes(&mut it.runs, runs), cx);
    }

    fn home(&self) -> PathBuf {
        self.platform().folders().path(Folder::Home).to_owned()
    }

    fn lines_are(
        &mut self,
        terminal: EntityId,
        change: impl FnOnce(&mut Its) -> bool,
        cx: &mut Cx<Self>,
    ) {
        if self.lines.of.get_mut(&terminal).is_some_and(change) {
            self.looks_at_lines(cx);
            cx.notify();
        }
    }

    /// Whether a mark of the person's makes any difference.
    fn has_marks(&self) -> bool {
        let is_marked =
            |it: &ContextSettings| it.class == Some(Class::Production) || it.is_class_unclear;
        self.options().is_on && self.options().contexts.values().any(is_marked)
    }

    fn named_by_lines(&self) -> Vec<Named> {
        let mut named = Vec::new();
        if !self.has_marks() {
            return named;
        }
        for (id, its) in &self.lines.of {
            for line in its.all() {
                let one = match &line.goes {
                    Goes::By(files) => Some(files.clone()),
                    // A pane that was opened in a context goes there, or nowhere.
                    Goes::Plain if !self.is_pinned(*id) => None,
                    _ => continue,
                };
                if !named.contains(&one) {
                    named.push(one);
                }
            }
        }
        named.truncate(MOST);
        named
    }

    /// Reads where the lines leave it to a file, now and every few seconds while one does.
    pub(crate) fn looks_at_lines(&mut self, cx: &mut Cx<Self>) {
        let wanted = self.named_by_lines();
        self.lines.current.retain(|it, _| wanted.contains(it));
        if wanted.is_empty() {
            (self.lines.reading, self.lines.files) = Default::default();
            return;
        }
        self.lines.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(read)) = this.update(cx, |this, cx| {
                    let wanted = this.named_by_lines();
                    let (files, platform) = (this.lines.files.clone(), this.platform().clone());
                    (!wanted.is_empty()).then(|| {
                        cx.background_executor().spawn(async move {
                            let mut files = files.lock().unwrap_or_else(PoisonError::into_inner);
                            files.read(&platform, wanted)
                        })
                    })
                }) else {
                    return;
                };
                let (current, next) = read.await;
                let taken = this.update(cx, |this, cx| {
                    if this.lines.current != current {
                        this.lines.current = current;
                        cx.notify();
                    }
                });
                if taken.is_err() {
                    return;
                }
                cx.background_executor().timer(next).await;
            }
        }));
    }

    /// What the bar of `terminal` says of where a line in it goes. Nothing, unless that is
    /// marked, or nobody can tell whether it is. `are_marks_read`: the settings that have the
    /// marks could be read.
    pub fn warns_of(&self, terminal: EntityId, are_marks_read: bool) -> Option<Word> {
        let its = self.lines.of.get(&terminal).filter(|_| self.options().is_on)?;
        if self.has_marks() {
            let known = |line| self.known(terminal, line).map(|it| it.said(line, self));
            let mut all = its.all().filter_map(known).collect::<Vec<_>>();
            // The worst first.
            all.sort_by_key(|(rank, _)| *rank);
            // One that nothing is known of may be marked where the marks aren't read.
            all.retain(|(_, word)| are_marks_read || word.is == WordIs::Warns);
            if let Some((_, word)) = all.into_iter().next() {
                return Some(word);
            }
        }
        if are_marks_read {
            return None;
        }
        let is_pins = |it: &&Typed| it.goes == Goes::Plain && self.is_pinned(terminal);
        let tool = &its.all().find(|it| !is_pins(it))?.tool;
        Some(Word {
            word: format!("{tool} · marks not read").into(),
            says: "What you marked as production can't be told from your settings as they are \
                   now, so nobody can say whether this goes to such a cluster. Look before you go \
                   on."
            .into(),
            is: WordIs::Warns,
        })
    }

    /// A line typed in a terminal whose header says it goes to a context marked as
    /// production, by that context's shown name: the first the Start card's T2 hears of.
    pub fn typed_production(&self) -> Option<String> {
        if !self.options().is_on || !self.has_marks() {
            return None;
        }
        let mut found: Vec<String> = Vec::new();
        for (terminal, its) in &self.lines.of {
            for line in its.all() {
                if let Some(Known::Production(name)) = self.known(*terminal, line) {
                    let settings = self.options().contexts.get(name);
                    let shown = settings.and_then(|it| it.display_name.clone());
                    found.push(shown.unwrap_or_else(|| name.to_owned()));
                }
            }
        }
        found.sort();
        found.into_iter().next()
    }

    fn known<'a>(&'a self, terminal: EntityId, line: &'a Typed) -> Option<Known<'a>> {
        let name = match &line.goes {
            Goes::To(name) => name,
            Goes::Unknown => return Some(Known::Untold),
            Goes::Plain if self.is_pinned(terminal) => return None,
            Goes::Plain => self.lines.current.get(&None)?.as_ref()?,
            Goes::By(files) => self.lines.current.get(&Some(files.clone()))?.as_ref()?,
        };
        let settings = self.options().contexts.get(name)?;
        match settings.class {
            Some(Class::Production) => Some(Known::Production(name)),
            _ if settings.is_class_unclear => Some(Known::Unclear(name)),
            _ => None,
        }
    }
}

fn becomes(was: &mut Vec<Typed>, now: Vec<Typed>) -> bool {
    let is_other = *was != now;
    *was = now;
    is_other
}

impl Its {
    fn all(&self) -> impl Iterator<Item = &Typed> {
        self.line.iter().chain(&self.runs)
    }
}

impl Known<'_> {
    fn said(self, line: &Typed, clusters: &Clusters) -> (u8, Word) {
        let tool = &line.tool;
        let title = |name: &str| {
            let settings = clusters.options().contexts.get(name);
            settings.and_then(|it| it.display_name.clone()).unwrap_or_else(|| name.to_owned())
        };
        let is_plain = line.goes == Goes::Plain;
        let probably = if is_plain { "probably " } else { "" };
        let why = match line.goes {
            Goes::To(_) => "Its words name that context.",
            Goes::By(_) => "It is the current context of the kubeconfig that its words name.",
            _ => {
                "It is the current context of your kubeconfig. A KUBECONFIG of this shell's own \
                 would change that, and Overterm doesn't look into it. A terminal opened from the \
                 Kubernetes page goes to one context for certain."
            }
        };
        let (rank, word, says, is) = match self {
            Self::Production(name) => (
                u8::from(is_plain),
                format!("{tool}: {probably}{} · PRODUCTION", title(name)),
                format!("{tool} here {probably}goes to {name}, which is production. {why}"),
                WordIs::Warns,
            ),
            Self::Unclear(name) => (
                2,
                format!("{tool}: {probably}{} · mark not understood", title(name)),
                format!(
                    "{tool} here {probably}goes to {name}. Your settings mark it as something \
                     nobody can understand, so it may be production. {why}"
                ),
                WordIs::Warns,
            ),
            Self::Untold => (
                3,
                format!("{tool}: cluster not known"),
                format!(
                    "What {tool} goes to is filled in by the shell, or is in a file that can't be \
                     placed. It may be a context you marked as production."
                ),
                WordIs::Quiet,
            ),
        };
        (rank, Word { word: word.into(), says: says.into(), is })
    }
}
