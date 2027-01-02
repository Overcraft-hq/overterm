//! A new worktree's roots, got ready for `validate` and the editor: each that the person has
//! initialised in the main checkout gets an init without its backend
//! ([`Session::prepare`](overterm_terraform_run::session::Session::prepare)). It gets there
//! what is there already, by the lock file, with no credential, and so nobody is asked. What
//! differs in anything is left for Init…, which shows it first, and that is said.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use futures::channel::oneshot;
use futures::executor::block_on;
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::roots::Kind;
use overterm_terraform_run::no_init;
use overterm_terraform_run::session::{How, Place};

use crate::Terraform;
use crate::known::Shared;
use crate::plan::sentence;
use crate::reading::{Listed, name};

/// One that hangs is stopped then.
const LONGEST: Duration = Duration::from_secs(5 * 60);

/// What goes on in a new worktree.
pub struct Preparing {
    /// The roots, by name, once it is known that something is downloaded for them. Never
    /// where nothing is.
    pub begins: oneshot::Receiver<Vec<String>>,
    /// Why one isn't ready, a sentence each.
    pub lacks: oneshot::Receiver<Vec<String>>,
}

impl Terraform {
    /// Gets the roots of `worktree` ready, one after the other, by those of the `main`
    /// checkout. It goes on whether anybody waits or not.
    pub fn prepare(&self, worktree: PathBuf, main: PathBuf) -> Preparing {
        let ((begin, begins), (tell, lacks)) = (oneshot::channel(), oneshot::channel());
        let shared = self.shared.clone();
        let prepares = move || {
            let mut lacks = Vec::new();
            let there = Listed::read(&shared, &main).zip(Listed::read(&shared, &worktree));
            if let Some((main, new)) = there {
                let wanted = wanted(&main, &new.checkout, &mut lacks);
                if !wanted.is_empty() {
                    let _ = begin.send(wanted.iter().map(|it| name(&it.0)).collect());
                }
                for (path, root) in wanted {
                    if let Err(why) = block_on(one(&shared, &main, &new.checkout, &path, &root)) {
                        lacks.push(format!("{} isn’t ready for validate. {why}", name(&path)));
                    }
                }
            }
            let _ = tell.send(lacks);
        };
        // Without a thread both ends are gone, and nobody waits.
        if self.is_on
            && let Err(error) =
                thread::Builder::new().name("terraform prepare".into()).spawn(prepares)
        {
            eprintln!("overterm: a new worktree's terraform isn't initialised: {error}");
        }
        Preparing { begins, lacks }
    }
}

/// The roots that get one, and in `lacks` why others don't.
fn wanted(main: &Listed, new: &Checkout, lacks: &mut Vec<String>) -> Vec<(String, Root)> {
    let roots = main.folders.iter().filter(|it| it.kind == Kind::Root);
    let mut wanted = Vec::new();
    for path in roots.map(|it| &it.path) {
        let (there, here) = (main.checkout.top().join(path), new.top().join(path));
        // One that came with the setup's files is as the person wants it.
        if !there.join(DATA).is_dir() || here.join(DATA).symlink_metadata().is_ok() {
            continue;
        }
        // Of a branch without the root there is nothing to say, nor of HCP Terraform's.
        let Some(root) = new.root(path).filter(|it| no_init(it).is_none()) else { continue };
        let Some(is_new) = is_new(&main.checkout, new, path) else { continue };
        match is_new {
            None => wanted.push((path.clone(), root)),
            Some(why) => lacks.push(format!(
                "{} isn’t initialised here: {why}. Init… in the Terraform panel shows what it gets.",
                name(path)
            )),
        }
    }
    wanted
}

/// What it gets in `new` that isn't in the main checkout already. `None`: nobody can say.
fn is_new(main: &Checkout, new: &Checkout, path: &str) -> Option<Option<String>> {
    let known = main.fetches(&main.top().join(path))?;
    Some(new.fetches(&new.top().join(path))?.is_new_beside(&known))
}

/// Where an init leaves what it got.
const DATA: &str = ".terraform";

async fn one(
    shared: &Shared,
    main: &Listed,
    new: &Checkout,
    path: &str,
    root: &Root,
) -> Result<(), String> {
    let said = |why: &dyn std::fmt::Display| sentence(&why.to_string());
    let place = Place {
        checkout: new.top().to_owned(),
        root: path.to_owned(),
        workspace: root.workspace.name().unwrap_or_default().to_owned(),
    };
    // The person was faster.
    if shared.session.last_init(&place).is_some_and(|it| !it.is_over()) {
        return Ok(());
    }
    let program = shared.program(&new.top().join(path), root.wanted.pin.is_some()).await?;
    let (there, here) = (main.checkout.clone(), new.clone());
    let at = path.to_owned();
    let look = Box::new(move || match is_new(&there, &here, &at) {
        Some(None) => Ok(None),
        _ => Err("what it gets has changed meanwhile: Init… shows it".to_owned()),
    });
    let run = shared.session.prepare(&program, root, place, look).await;
    let run = run.map_err(|why| said(&why))?;
    match run.wait(LONGEST).end {
        Some(end) => match end.how {
            How::Passed | How::Stopped | How::LetGo => Ok(()),
            How::Failed(why) => Err(said(&why)),
        },
        None => {
            if let Some(stopper) = run.stopper() {
                stopper.stop();
            }
            Err("Its init took longer than 5 minutes, and was stopped.".to_owned())
        }
    }
}
