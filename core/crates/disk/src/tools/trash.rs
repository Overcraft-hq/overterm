//! An agent asks for folders of its own checkout to go to the trash. It is
//! held to everything that a person's own press is, and to more: only its
//! checkout's, nothing where a person would have to type a name, one question
//! a minute, and none any more for a pane where a folder changed while it was
//! moved.
//!
//! The person's answer isn't got here. Without a yes, the [`Asked`] is dropped.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::answers::Answer;
use super::asking::{Agents, Caller, Scene};
use crate::cleaner::{self, Around};
use crate::place::{Facts, Known, Place};
use crate::question::{Left, Question};
use crate::reclaim::{Item, Policy, Source};
use crate::review::{self, Row};
use crate::rules::Class;
use crate::system::{Computer, Os};
use crate::text;

/// The person is asked for one pane no more often than this.
const EVERY: Duration = Duration::from_secs(60);

/// What the person is asked, for one call.
#[must_use]
pub struct Asked {
    asked: cleaner::Asked,
    pane: String,
    checkout: PathBuf,
    left: Vec<Left>,
}

impl Asked {
    pub fn question(&self) -> &Question {
        self.asked.question()
    }
}

/// What is known around a folder now.
struct Now {
    known: Known,
    with_a_tab: Known,
    production: Known,
}

impl Now {
    fn read(scene: &dyn Scene, home: &Path) -> Self {
        let checkouts = scene.checkouts();
        let with_a_tab = checkouts.iter().filter(|one| !one.tabs.is_empty());
        let with_a_tab = with_a_tab.map(|one| one.path.clone());
        Self {
            with_a_tab: Known::new(&Computer, home, with_a_tab),
            production: Known::new(&Computer, home, scene.production()),
            known: Known::new(&Computer, home, checkouts.into_iter().map(|one| one.path)),
        }
    }

    /// Why an agent can't ask for this one: a person would have to type a name,
    /// and an agent types none.
    fn typed(&self, item: &Item, source: &Source, checkout: &Path) -> Option<String> {
        let policy = Policy { os: Os::HERE, known: &self.known, source };
        let place =
            self.known.place(&item.path, &Facts::read(&Computer, &item.path, &self.known.home));
        policy.typed(&[(item.clone(), place)], &self.with_a_tab, &self.production)?;
        Some(format!(
            "Overterm asks the person to type a name before “{}” goes (dependencies in a checkout \
             with a tab open, or a checkout marked as production): ask them to move it on the Disk \
             page.",
            text::inside(&item.path, checkout)
        ))
    }
}

impl Agents {
    /// The question about those of `folders` that may go. `is_asked`: the
    /// person will be, and hasn't allowed it beforehand.
    ///
    /// # Errors
    ///
    /// The agent's answer, where there is nothing to ask.
    pub fn ask_to_move(
        &self,
        folders: &[String],
        caller: &Caller<'_>,
        is_asked: bool,
    ) -> Result<Asked, Answer> {
        let refused = |why: &str| Err(self.out.refused(why));
        let Some(checkout) = caller.checkout else { return Err(self.out.not_in_a_checkout()) };
        if let Some(why) = self.cleaner.folders_stay() {
            return refused(&why);
        }
        if self.state().barred.contains(caller.pane) {
            return refused(
                "A folder changed while an earlier disk_trash of yours moved it — a folder above \
                 it was swapped — so Overterm takes no more of these from this pane this session. \
                 Tell the person what you want moved; they can do it on the Disk page. Nothing \
                 was moved.",
            );
        }
        let Some(git) = &self.git else {
            return refused("Git isn’t there to say what is build output here. Nothing was moved.");
        };
        let (Some(latest), _) = self.reading(checkout) else {
            return refused(
                "Disk hasn’t measured your checkout yet: ask again in a moment. Nothing was moved.",
            );
        };
        let reading = latest.reading;
        let source = reading.source();
        let now = Now::read(&*self.scene, &self.out.home);
        let own = Known::new(&Computer, &self.out.home, [checkout.to_owned()]);
        let mut left = Vec::new();
        let mut rows = Vec::new();
        for folder in folders {
            let path = checkout.join(folder);
            let Some(row) = reading.folder(&path) else {
                let why = format!(
                    "“{}” isn’t a folder Disk listed in your checkout: disk_checkout says what it \
                     lists.",
                    text::shown(folder)
                );
                left.push(Left { path, why });
                continue;
            };
            let facts = Facts::read(&Computer, &path, &self.out.home);
            let place = now.known.place(&path, &facts);
            let is_own = match &place {
                Place::Checkout(its) => its == checkout || now.known.is_among(its, &own),
                // The rules say what is wrong with that.
                Place::Repository(_) => true,
                Place::Outside => false,
            };
            let why = if is_own {
                self.cleaner
                    .refusal(&row.item, &source, &now.known, false)
                    .or_else(|| now.typed(&row.item, &source, checkout))
            } else {
                Some(format!(
                    "“{}” is not in your own checkout (another worktree or repository): only your \
                     checkout’s folders are yours to ask about.",
                    text::shown(folder)
                ))
            };
            match why {
                Some(why) => left.push(Left { path, why }),
                None => rows.push(row),
            }
        }
        let rows: Vec<Row> = review::outermost(&rows).into_iter().cloned().collect();
        let items = rows.iter().map(|row| row.item.clone()).collect();
        let live = |folder: &Path| self.scene.live(folder);
        let around = Around { known: &now.known, git: &**git, watch: &live };
        let words = |items: &[(Item, Place)], more: &[Left]| {
            left.extend(more.iter().cloned());
            let may: HashSet<&Path> = items.iter().map(|(item, _)| &*item.path).collect();
            let rows: Vec<Row> =
                rows.iter().filter(|row| may.contains(&*row.item.path)).cloned().collect();
            let shared = HashMap::from([(reading.scan.path.clone(), &reading.scan.shared)]);
            let frees = review::frees(&rows, &shared);
            question(checkout, &rows, frees, &self.out.home)
        };
        let asked = match self.cleaner.ask_to_move(items, &source, around, words) {
            Ok(asked) => asked,
            Err(more) => {
                left.extend(more);
                return Err(self.out.moved(checkout, &[], &left));
            }
        };
        if is_asked {
            let mut state = self.state();
            let before = state.asked.get(caller.pane);
            if before.is_some_and(|at| at.elapsed() < EVERY) {
                drop(state);
                return refused(
                    "You asked to move folders to the trash less than a minute ago: Overterm asks \
                     the person at most once a minute. Tell the person what you want moved \
                     instead. Nothing was moved.",
                );
            }
            state.asked.insert(caller.pane.to_owned(), Instant::now());
        }
        let (pane, checkout) = (caller.pane.to_owned(), checkout.to_owned());
        Ok(Asked { asked, pane, checkout, left })
    }

    /// The person said yes: moves them, each looked at again just before.
    pub fn go(&self, Asked { asked, pane, checkout, mut left }: Asked) -> Answer {
        let items = asked.items().to_vec();
        let (Some(git), Some(agreed)) = (&self.git, asked.agreed("")) else {
            return self.out.moved(&checkout, &[], &left);
        };
        let now = Now::read(&*self.scene, &self.out.home);
        let live = |folder: &Path| self.scene.live(folder);
        let around = Around { known: &now.known, git: &**git, watch: &live };
        // A tab may have been opened since, or the checkout marked.
        let stays = |item: &Item| {
            let now = Now::read(&*self.scene, &self.out.home);
            now.typed(item, asked.source(), &checkout)
        };
        let outcome = self.cleaner.go_unless(agreed, around, stays);
        if outcome.is_swapped {
            self.state().barred.insert(pane);
        }
        if !outcome.gone.is_empty() {
            self.census.gone(&outcome.gone);
        }
        let moved: Vec<Item> =
            items.into_iter().filter(|item| outcome.gone.contains(&item.path)).collect();
        left.extend(outcome.left);
        self.out.moved(&checkout, &moved, &left)
    }
}

/// Each folder with what brings it back and what it frees, then all of them.
fn question(checkout: &Path, rows: &[Row], frees: Option<u64>, home: &Path) -> Question {
    let os = Os::HERE;
    let trash = os.trash();
    let mut lines = vec![format!("In your checkout “{}”:", text::name(checkout))];
    lines.extend(rows.iter().map(|row| {
        let size = row.item.size.map_or_else(|| "size not known".to_owned(), text::size);
        let mut line = format!(
            "• {}/ — {} {size}",
            text::inside(&row.item.path, checkout),
            review::comes_back(&row.item)
        );
        if let Some(frees) = row.frees {
            line.push_str(&format!(", frees about {}", text::size(frees)));
        }
        line
    }));
    lines.push(String::new());
    lines.push(format!("{}.", review::totals(rows, frees, os)));
    lines.push(format!(
        "They go to the {trash} — nothing is freed until it is emptied, and they can be put back \
         until then. Each is checked again just before it moves."
    ));
    if rows.iter().any(|row| row.item.class == Some(Class::Dependencies)) {
        lines.push("Dependencies come back only with the network.".to_owned());
    }
    let paths: Vec<&Path> = rows.iter().map(|row| &*row.item.path).collect();
    Question {
        title: format!("Let the agent move folders of its checkout to the {trash}?"),
        scope: crate::question::scope(&paths, home),
        detail: lines.join("\n"),
        button: "Allow".to_owned(),
        typed: None,
    }
}
