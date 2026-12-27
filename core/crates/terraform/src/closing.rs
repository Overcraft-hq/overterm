//! What a person is asked before something is closed that would take a terraform with it.
//!
//! - **One in a terminal dies with its pane**, at once: its lock stays, and what it was
//!   making is in no state. Whatever the person has set about closing, they are asked.
//! - **An apply of Overterm's goes on without it.** It is asked about all the same when
//!   the app quits: something that goes on behind a closed app is a surprise.
//! - **A real test of Overterm's is asked to end when it quits**, and ends in its own time.
//!   Nobody is there any more to say whether it took away all it made. A plan has nothing
//!   to lose, and nobody is asked for one: it is [said](plans_go) in what is asked anyway.

use std::time::Duration;

use crate::command::Command;
use crate::said::escaped;

/// What is being closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Pane,
    Tab,
    Window,
    App,
}

/// A terraform in a terminal that is closed with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InPane {
    pub command: Command,
    /// `envs/prod`; `None` where the system doesn't tell where it works.
    pub root: Option<String>,
    /// "this pane", or its tab's title.
    pub place: String,
}

/// An apply or a real test that Overterm has started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ours {
    pub root: String,
    /// Since when it runs.
    pub age: Duration,
    /// Whether it goes on without the app
    /// (`Processes::can_outlive_the_app`).
    pub outlives_the_app: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub detail: String,
    /// The last one is what Escape does.
    pub buttons: Vec<Button>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Asks the terraforms in the panes to end, as Ctrl-C does, and keeps what was to be
    /// closed until they have.
    Interrupt,
    /// Closes, whatever that does to them.
    CloseAnyway,
    /// Once they have ended.
    CloseNow,
    Cancel,
}

impl Button {
    pub fn word(self, closing: Closing) -> &'static str {
        match (self, closing) {
            (Self::Interrupt, _) => "Interrupt",
            (Self::CloseAnyway, Closing::App) => "Quit Anyway",
            (Self::CloseAnyway, _) => "Close Anyway",
            (Self::CloseNow, Closing::App) => "Quit Now",
            (Self::CloseNow, _) => "Close Now",
            (Self::Cancel, _) => "Cancel",
        }
    }
}

impl InPane {
    /// Whether it loses something when it dies at once: what changes a thing or a state,
    /// and what nobody can tell.
    pub fn is_guarded(&self) -> bool {
        self.command.is_write()
    }

    /// `terraform apply`.
    fn name(&self) -> String {
        let tool = escaped(&self.command.tool);
        match &self.command.operation {
            Some(operation) => format!("{tool} {}", escaped(operation)),
            None => tool.into_owned(),
        }
    }

    fn at(&self) -> String {
        let place = escaped(&self.place);
        match &self.root {
            Some(root) => format!("{} ({place})", escaped(root)),
            None => place.into_owned(),
        }
    }

    /// For its pane's header once it was interrupted.
    pub fn is_ending(&self) -> String {
        format!("{} was interrupted and is ending", self.name())
    }
}

/// What is asked before `closing`, `None` where nothing would be lost. `applies` and
/// `tests` are Overterm's own, and only the app's end is anything to them.
pub fn question(
    closing: Closing,
    panes: &[InPane],
    applies: &[Ours],
    tests: &[Ours],
) -> Option<Words> {
    let (applies, tests) = match closing {
        Closing::App => (applies, tests),
        _ => (&[][..], &[][..]),
    };
    let panes: Vec<&InPane> = panes.iter().filter(|one| one.is_guarded()).collect();
    let mut titles = Vec::new();
    let mut details = Vec::new();
    if let Some(first) = panes.first() {
        titles.push(format!(
            "{} is running in {}{}",
            first.name(),
            first.at(),
            and_more(panes.len(), "terraform", "terraforms")
        ));
        let what = match closing {
            Closing::Pane => "Closing the pane",
            Closing::Tab => "Closing the tab",
            Closing::Window => "Closing the window",
            Closing::App => "Quitting",
        };
        details.push(format!(
            "{what} kills it at once: its lock may stay, and what it was making may be in no \
             state. Interrupt asks it to end, as Ctrl-C does, and keeps everything open until it \
             has."
        ));
    }
    // One that ends with the app is what the person has to read first.
    let mut ordered: Vec<&Ours> = applies.iter().collect();
    ordered.sort_by_key(|one| one.outlives_the_app);
    if let Some(first) = ordered.first() {
        titles.push(format!(
            "An apply has been running in {} for {}{}",
            escaped(&first.root),
            how_long(first.age),
            and_more(applies.len(), "apply", "applies")
        ));
        details.push(match first.outlives_the_app {
            true => "It goes on without Overterm, which finds it again the next time it is \
                     started and says how it ended."
                .to_owned(),
            false => "Here it ends with Overterm: whatever has started Overterm lets no \
                      program outlive it. The apply would be cut off in the middle, its lock may \
                      stay, and what it was making may be in no state. Wait for it, or stop it \
                      first."
                .to_owned(),
        });
    }
    if let Some(first) = tests.first() {
        titles.push(format!(
            "A test that makes real things has been running in {} for {}{}",
            escaped(&first.root),
            how_long(first.age),
            and_more(tests.len(), "test", "tests")
        ));
        details.push(
            "Quitting asks it to end. It then takes away what it made in its own time, and nobody \
             will say whether it has."
                .to_owned(),
        );
    }
    let mut titles = titles.into_iter();
    let title = format!("{}.", titles.next()?);
    let rest = titles.map(|title| format!("{title}."));
    let mut buttons = vec![Button::CloseAnyway, Button::Cancel];
    if !panes.is_empty() {
        buttons.insert(0, Button::Interrupt);
    }
    // Each title that isn't the first stands before its own detail.
    let mut details = details.into_iter();
    let first = details.next()?;
    let rest = rest.zip(details).map(|(title, detail)| format!("{title} {detail}"));
    let detail = [first].into_iter().chain(rest).collect::<Vec<_>>().join("\n\n");
    Some(Words { title, detail, buttons })
}

/// That the plans on their way, of these roots, go with the app. No question of its own.
pub fn plans_go(roots: &[String]) -> Option<String> {
    let root = escaped(roots.first()?);
    Some(match roots.len() {
        1 => format!("A plan of {root} is on its way, and is lost with Overterm."),
        _ => format!(
            "Plans are on their way, of {root}{}, and are lost with Overterm.",
            and_more(roots.len(), "root", "roots")
        ),
    })
}

/// The same of the inits: what is left of one is found by whoever comes next.
pub fn inits_go(roots: &[String]) -> Option<String> {
    let root = escaped(roots.first()?);
    Some(match roots.len() {
        1 => format!(
            "An init of {root} is on its way, and ends with Overterm: its .terraform may be left \
             half made. Another init mends that."
        ),
        _ => format!(
            "Inits are on their way, of {root}{}, and end with Overterm: what they make in \
             .terraform may be left half made. Other inits mend that.",
            and_more(roots.len(), "root", "roots")
        ),
    })
}

/// Once all that was interrupted has ended.
pub fn has_ended(closing: Closing, panes: &[InPane]) -> Option<Words> {
    let first = panes.first()?;
    let more = and_more(panes.len(), "terraform", "terraforms");
    let what = match closing {
        Closing::Pane => "Close the pane",
        Closing::Tab => "Close the tab",
        Closing::Window => "Close the window",
        Closing::App => "Quit",
    };
    Some(Words {
        title: format!("{} has ended in {}{more}.", first.name(), first.at()),
        detail: format!(
            "Its state is as terraform left it: what it was changing may be marked as tainted. \
             {what} now?"
        ),
        buttons: vec![Button::CloseNow, Button::Cancel],
    })
}

fn and_more(count: usize, one: &str, many: &str) -> String {
    match count.saturating_sub(1) {
        0 => String::new(),
        1 => format!(", and 1 more {one}"),
        more => format!(", and {more} more {many}"),
    }
}

fn how_long(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    match minutes {
        0 => format!("{} s", age.as_secs()),
        1..60 => format!("{minutes} min"),
        _ => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}
