//! A pull request's review note, with its files to tick, and the note sent back as a comment.
//!
//! GitHub is asked by the person's own `gh`, and what is sent others can read: it is asked
//! every time, with all that is sent and where to, and sent only where the checkout's own
//! repository has that pull request at the link that the note was made for.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Window};
use jiff::ZonedDateTime;
use overterm_field::here;
use overterm_github::program::{Gh, GhError, answer};
use overterm_masking::tokens::mask_tokens;
use overterm_notes::work::{PullRequest, comment};
use overterm_platform::Folder;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_window::Confirmation;

use crate::checkout::Checkout;
use crate::panel::Shown;
use crate::session::written;

const NO_NOTE: &str = "Open a review note first: Review Note for This Pull Request makes one.";

/// A pull request of a checkout's own repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    pub checkout: PathBuf,
    pub number: u64,
}

type ShownPull = Rc<dyn Fn(&App) -> Option<Pull>>;

/// The window's pane that shows a pull request.
#[derive(Clone)]
pub struct Pulls {
    /// The one that it shows.
    pub shown: ShownPull,
    /// Something was sent to a pull request: it may be the one that it shows.
    pub sent: Rc<dyn Fn(&mut App)>,
}

/// `gh`, and what runs it.
#[derive(Clone)]
pub struct Asks {
    pub gh: Gh,
    pub processes: Processes,
}

impl Asks {
    /// None where there is no `gh`.
    pub fn find(processes: &Processes, environment: &Environment) -> Option<Self> {
        let gh = Gh::find(processes, environment)?;
        Some(Self { gh, processes: processes.clone() })
    }

    /// On a thread that may wait.
    fn ask(&self, folder: &Path, asked: &[&str], sends: Option<&str>) -> Result<String, String> {
        let asked: Vec<String> = asked.iter().map(|it| (*it).to_owned()).collect();
        let mut run = self.gh.read(folder, &asked);
        if let Some(sends) = sends {
            run = run.input(sends);
        }
        answer(self.processes.run(run, &Cancel::new())).map_err(|why| why.to_string())
    }
}

/// What is sent of a note, and to which pull request.
#[derive(Debug, PartialEq, Eq)]
struct Sends {
    number: u64,
    link: String,
    /// `owner/repository#42`
    to: String,
    body: String,
}

impl Sends {
    fn of(note: &str) -> Result<Self, String> {
        let (number, link) = PullRequest::of_note(note).ok_or(
            "This note names no pull request: a review note says which in its “pr” property.",
        )?;
        // A number alone would go to whichever repository the checkout is of.
        let known = link.and_then(|it| Some((PullRequest::reference(&it)?, it)));
        let (to, link) = known.ok_or_else(|| {
            format!("This note names pull request #{number} but not its link, which a review note has in its “url” property.")
        })?;
        if !to.ends_with(&format!("#{number}")) {
            return Err(format!(
                "This note’s “pr” says #{number}, and its “url” {to}: nothing was posted."
            ));
        }
        // Others read it: no token goes there.
        let body = comment(note).map(|it| mask_tokens(&it).0);
        let body = body.ok_or("The note says nothing to post yet.")?;
        Ok(Self { number, link: link.trim().to_owned(), to, body })
    }

    /// Whether the checkout's repository has it, at that link.
    fn check(&self, asks: &Asks, checkout: &Path) -> Result<(), String> {
        let number = self.number.to_string();
        let said =
            asks.ask(checkout, &["pr", "view", &number, "--json", "url", "--jq", ".url"], None);
        let said = said.map_err(|why| format!("Nothing was posted: {why}"))?;
        if PullRequest::is_same_link(&said, &self.link) {
            return Ok(());
        }
        let name = checkout.file_name().unwrap_or_default().to_string_lossy();
        Err(format!(
            "Pull request #{number} of “{name}” isn’t the one that this note was made for: nothing was posted."
        ))
    }

    fn question(&self) -> Confirmation {
        let lines = self.body.lines().map(|it| it.to_owned().into());
        Confirmation {
            title: format!("Post this note as a comment on {}?", self.to).into(),
            scope: Some(
                format!("GitHub · {} · everyone who can read it sees it", self.link).into(),
            ),
            is_grave: true,
            note: Some("As it reads here, without its properties:".into()),
            lines: lines.collect(),
            button: "Post".into(),
            ..Confirmation::default()
        }
    }
}

impl Shown {
    /// The note of the pull request that the window's pane shows, else of the one of the
    /// branch in front: opened, or made first. One that is there is never written again.
    pub fn open_review_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.place(window, cx) else { return };
        let hub = self.hub.read(cx);
        let (git, asks) = (hub.git.clone(), hub.asks.clone());
        let home = hub.platform.folders().path(Folder::Home).to_owned();
        let shown = self.pulls.as_ref().and_then(|it| (it.shown)(cx));
        let front = self.window.upgrade();
        let front = front.and_then(|it| it.read(cx).directory().map(Path::to_owned));
        let place = place();
        cx.spawn_in(window, async move |this, cx| {
            let vault = place.vault.clone();
            let made = cx.background_executor().spawn(async move {
                let (folder, number) = match shown {
                    Some(it) => (Some(it.checkout), Some(it.number.to_string())),
                    None => (front, None),
                };
                let on =
                    git.zip(folder).and_then(|(git, it)| Checkout::of(&git, &it, &Cancel::new()));
                let on = on.ok_or(
                    "A review note is a pull request’s: open a tab in its checkout first.",
                )?;
                let asks = asks.ok_or_else(|| GhError::NotInstalled.to_string())?;
                let mut asked = vec!["pr", "view"];
                asked.extend(number.as_deref());
                asked.extend(["--json", PullRequest::FIELDS]);
                let said = asks.ask(&on.top, &asked, None);
                let said = said.map_err(|why| {
                    format!("There is no pull request to write a note for: {why}")
                })?;
                let pull = PullRequest::read(said.as_bytes())
                    .ok_or("What gh said of the pull request couldn’t be read.")?;
                let path = PullRequest::path(&on.repository, pull.number);
                let checkout = written(&on.top, &home);
                let text = || Ok(pull.text(&on.repository, &checkout, &ZonedDateTime::now()));
                let made = vault.ensure(&path, text).map_err(|why| why.to_string())?;
                Ok::<PathBuf, String>(vault.root().join(made.path))
            });
            let made = made.await;
            place.read_again(cx);
            here::update(&this, cx, |this, window, cx| match made {
                Ok(file) => this.open_file(file, window, cx),
                Err(why) => this.tell(why, window, cx),
            });
        })
        .detach();
    }

    /// Asks, then sends the note in front to its pull request.
    pub fn post_review_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.front.file.clone().filter(|_| self.front_note(cx).is_some());
        let workspace = self.window.upgrade();
        let written = workspace.and_then(|it| (self.files.reads)(it.read(cx), cx));
        let Some((file, written)) = file.zip(written) else {
            return self.tell(NO_NOTE.to_owned(), window, cx);
        };
        let sends = match Sends::of(&written.text) {
            Ok(sends) => sends,
            Err(why) => return self.tell(why, window, cx),
        };
        let Some(asks) = self.hub.read(cx).asks.clone() else {
            return self.tell(GhError::NotInstalled.to_string(), window, cx);
        };
        let checkout = self.hub.update(cx, |it, cx| it.checkout_of(&file, cx));
        cx.spawn_in(window, async move |this, cx| {
            let checkout = checkout.await;
            let checked = cx.background_executor().spawn({
                let asks = asks.clone();
                async move {
                    let checkout = checkout.ok_or_else(|| {
                        format!("Open a tab in the checkout that has {} first.", sends.to)
                    })?;
                    sends.check(&asks, &checkout)?;
                    Ok::<_, String>((sends, checkout))
                }
            });
            let checked = checked.await;
            here::update(&this, cx, |this, window, cx| match checked {
                Ok((sends, checkout)) => this.ask_to_send(sends, checkout, asks, window, cx),
                Err(why) => this.tell(why, window, cx),
            });
        })
        .detach();
    }

    fn ask_to_send(
        &mut self,
        sends: Sends,
        checkout: PathBuf,
        asks: Asks,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let question = sends.question();
        let this = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            if !yes {
                return;
            }
            let _ = this.update(cx, |_, cx| {
                let sending = cx.background_executor().spawn(async move {
                    // By its link: the checkout may be another's by now.
                    let asked = ["pr", "comment", &sends.link, "--body-file", "-"];
                    asks.ask(&checkout, &asked, Some(&sends.body))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let sent = sending.await;
                    here::update(&this, cx, |this, window, cx| match sent {
                        Ok(_) => {
                            if let Some(pulls) = this.pulls.clone() {
                                (pulls.sent)(cx);
                            }
                        }
                        Err(why) => this.tell(format!("The note wasn’t posted: {why}"), window, cx),
                    });
                })
                .detach();
            });
        };
        self.ask(window, cx, move |it, window, cx| it.confirm(question, answered, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::Sends;

    fn note(pr: &str, url: &str, body: &str) -> String {
        format!("---\npr: {pr}\nurl: {url}\n---\n{body}")
    }

    #[test]
    fn a_note_is_sent_only_where_it_says() {
        let link = "https://github.com/acme/shop/pull/7";
        let sends = Sends::of(&note("7", link, "# PR #7\n\nFine.\n")).unwrap();
        assert_eq!((sends.to.as_str(), sends.body.as_str()), ("acme/shop#7", "# PR #7\n\nFine."));
        for (note, why) in [
            ("# Fine\n".to_owned(), "names no pull request"),
            (note("7", "7", "Fine"), "not its link"),
            (note("8", link, "Fine"), "nothing was posted"),
            (note("7", link, "\n"), "nothing to post"),
        ] {
            let said = Sends::of(&note).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        let token = format!("ghp_{}", "a1B2".repeat(9));
        let sends = Sends::of(&note("7", link, &format!("with {token}"))).unwrap();
        assert!(!sends.body.contains(&token), "{}", sends.body);
    }
}
