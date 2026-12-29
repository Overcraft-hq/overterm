//! What goes on with the files of a container ([`within`](crate::within)), by `kubectl`.

use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::oneshot;
use overterm_platform::process::{Cancel, Keep, ProcessError, Run, Stopped};

use super::changes::Waits;
use super::{Kubectls, Ways};
use crate::change::{READ_ONLY, spoken};
use crate::forward::last_line;
use crate::inside::{Entry, Inside};
use crate::within::{self, Copied, Ended, Exec, Folder, Hears, Home, Listing, OneFile, To, shown};
use crate::{Context, Kubectl};

type Heard = Box<dyn FnMut(&[u8]) -> bool + Send>;

impl Ways {
    /// The context as it is marked now, if it is still the one that was meant and lets it.
    fn lets(&self, entry: &Entry, writes: bool) -> Result<Context, String> {
        self.is_asked(&entry.context)?;
        let all = self.lock();
        let context = all.rules.contexts().get(&entry.context.name).cloned();
        let context = context.unwrap_or_else(|| entry.context.clone());
        match Inside::Files.refused(&context) {
            Some(why) => Err(why.into()),
            None if writes && !context.is_writable() => Err(READ_ONLY.into()),
            None => Ok(context),
        }
    }

    /// On a thread of its own. It ends if nobody waits for it any more.
    fn exec(
        &self,
        context: Context,
        exec: Exec,
        hears: Heard,
    ) -> impl Future<Output = Result<Ended, String>> + Send + 'static {
        let opens = self.0.opens.clone();
        async move {
            let (says, said) = oneshot::channel();
            let cancel = Cancel::new();
            let mut waits = Waits(Some(cancel.clone()));
            let runs = move || drop(says.send(opens.exec(&context, exec, hears, &cancel)));
            let thread = std::thread::Builder::new().name("overterm-kube".into()).spawn(runs);
            let nobody = || "kubectl couldn't be started.".to_owned();
            thread.map_err(|_| nobody())?;
            let ended = said.await.unwrap_or_else(|_| Err(nobody()));
            waits.0 = None;
            ended
        }
    }

    /// What is in `folder`, which is a whole path.
    pub fn lists(
        &self,
        entry: &Entry,
        home: &Home,
        folder: &str,
    ) -> impl Future<Output = Result<Listing, String>> + Send + 'static {
        let most = within::MOST_LISTED.to_string();
        let words = [folder, &most];
        let exec =
            within::exec(at(entry, home), within::lists(), &words, None, within::LISTS_WITHIN);
        let (ways, entry, folder) = (self.clone(), entry.clone(), shown(folder));
        async move {
            let context = ways.lets(&entry, false)?;
            let answer = Arc::new(Mutex::new(Vec::new()));
            let hears = {
                let answer = answer.clone();
                move |more: &[u8]| {
                    let mut all = lock(&answer);
                    let room = within::LISTING - all.len();
                    all.extend_from_slice(&more[..more.len().min(room)]);
                    more.len() < room
                }
            };
            let ended = ways.exec(context, exec, Box::new(hears)).await;
            let answer = std::mem::take(&mut *lock(&answer));
            let is_whole = answer.len() < within::LISTING;
            let ended = ended.map(|it| within::why(&it, &folder));
            match ended {
                Ok(Some(why)) | Err(why) if is_whole => Err(why),
                _ => Ok(Listing::read(&answer, is_whole)),
            }
        }
    }

    /// The file or the folder at `path`, written here. A person chose where.
    pub fn copies_out(
        &self,
        entry: &Entry,
        home: &Home,
        path: &str,
        is_folder: bool,
        to: To,
    ) -> impl Future<Output = Result<Copied, String>> + Send + 'static {
        let words: Vec<_> = std::iter::once(path).chain(within::held(home)).collect();
        let script = within::takes(is_folder);
        let exec = within::exec(at(entry, home), &script, &words, None, within::COPIES_WITHIN);
        let (ways, entry, path) = (self.clone(), entry.clone(), path.to_owned());
        async move {
            if path == "/" {
                return Err("That is all that the container has: choose a folder in it.".into());
            }
            let context = ways.lets(&entry, false)?;
            let made = if is_folder { Made::folder(to)? } else { Made::file(to)? };
            let made = Arc::new(Mutex::new(Some(made)));
            let hears = {
                let made = made.clone();
                move |more: &[u8]| lock(&made).as_mut().is_some_and(|it| it.hears(more))
            };
            let ended = ways.exec(context, exec, Box::new(hears)).await;
            let made = lock(&made).take().ok_or("It was given up.")?;
            // Why no more was wanted, before what became of who was still at it.
            if let Some(why) = made.failed() {
                return Err(why);
            }
            if let Some(why) = within::why(&ended?, &shown(&path)) {
                return Err(why);
            }
            made.ends()
        }
    }

    /// `file` as `name` in `folder`: a change of the container, that a person said yes to.
    /// `replaces`: they were told that something has the name.
    pub fn copies_in(
        &self,
        entry: &Entry,
        home: &Home,
        folder: &str,
        name: &str,
        file: Vec<u8>,
        replaces: bool,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static {
        let size = file.len().to_string();
        let how = if replaces { "replaces" } else { "new" };
        let words = [folder, name, &size, how];
        let is_name = within::fits_here(name) && within::path(folder, "/").is_some();
        let is_short = file.len() as u64 <= within::MOST_IN;
        let script = within::puts();
        let exec = within::exec(at(entry, home), script, &words, Some(file), within::COPIES_WITHIN);
        let (ways, entry, name) = (self.clone(), entry.clone(), shown(name));
        async move {
            if !is_name || !is_short {
                return Err(format!("{name} can't be copied into a container from here."));
            }
            ways.lets(&entry, true)?;
            // A pod that was made anew has the name of the one that was asked about.
            let there = ways.object(&entry.context, &entry.place).await.map_err(|it| it.why)?;
            let uid = there.as_ref().and_then(|it| it["metadata"]["uid"].as_str());
            if uid != entry.uid.as_deref() || uid.is_none() {
                return Err(format!(
                    "Nothing was copied: {} isn't the one any more that you were asked about.",
                    spoken(&entry.place)
                ));
            }
            // And once more: it may be marked otherwise since.
            let context = ways.lets(&entry, true)?;
            let ended = ways.exec(context, exec, Box::new(|_| true)).await?;
            within::why(&ended, &name).map_or(Ok(()), Err)
        }
    }
}

fn at<'a>(entry: &'a Entry, home: &'a Home) -> (Option<&'a str>, &'a str, &'a str) {
    (entry.place.namespace.as_deref(), &entry.place.name, &home.container)
}

fn lock<T>(it: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Made {
    File(Box<OneFile>),
    Folder(Box<Folder>),
}

impl Made {
    fn file(to: To) -> Result<Self, String> {
        Ok(Self::File(Box::new(OneFile::new(to)?)))
    }

    fn folder(to: To) -> Result<Self, String> {
        Ok(Self::Folder(Box::new(Folder::new(to)?)))
    }

    fn hears(&mut self, more: &[u8]) -> bool {
        match self {
            Self::File(it) => it.hears(more),
            Self::Folder(it) => it.hears(more),
        }
    }

    fn failed(&self) -> Option<String> {
        match self {
            Self::File(it) => it.failed(),
            Self::Folder(it) => it.failed(),
        }
    }

    fn ends(self) -> Result<Copied, String> {
        match self {
            Self::File(it) => it.ends(),
            Self::Folder(it) => it.ends(),
        }
    }
}

impl Kubectls {
    pub(super) fn execs(
        &self,
        context: &Context,
        exec: Exec,
        mut hears: Hears<'static>,
        cancel: &Cancel,
    ) -> Result<Ended, String> {
        let Self { platform, processes, environment, set } = self;
        let kubectl = Kubectl::find(platform, environment, set.as_deref());
        let words = exec.words.into_iter().map(Into::into).collect();
        let command = kubectl.and_then(|it| it.command(context, words));
        let command = command.map_err(|it| it.said(&context.name))?;
        let enough = cancel.clone();
        let run = Run::new(command)
            .input(exec.input)
            .timeout(Some(exec.within))
            .keep_stdout(Keep::First(0))
            .keep_stderr(Keep::Last(16 << 10))
            .on_stdout(move |more| {
                if !hears(more) {
                    enough.cancel();
                }
            });
        let finished = processes.run(run, cancel).map_err(|it| match it {
            ProcessError::Cancelled => "It was stopped.".to_owned(),
            why => format!("kubectl couldn't start: {why}."),
        })?;
        match finished.stopped {
            Some(Stopped::TimedOut) => {
                return Err(format!("kubectl wasn't done in {} s.", exec.within.as_secs()));
            }
            Some(_) => return Err("It was stopped.".into()),
            None => {}
        }
        let said = String::from_utf8_lossy(&finished.stderr);
        // Of a script that ends by itself `kubectl` says its number, and nothing of why.
        let said: Vec<_> =
            said.lines().filter(|it| !it.starts_with("command terminated with")).collect();
        Ok(Ended {
            code: finished.exit.shell_code().unwrap_or(1),
            said: last_line(&said.join("\n")).unwrap_or_default(),
        })
    }
}

#[cfg(all(test, unix))]
mod tests;
