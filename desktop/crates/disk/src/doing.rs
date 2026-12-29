//! What goes, from the key to the end. What the list knows says whether the
//! person is asked at all; then the core looks at each again and puts the
//! question; and after the yes it looks once more, one by one, just before.
//! Only the core's `Cleaner` takes anything away, and only for that yes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{App, AsyncWindowContext, Context, PromptLevel, WeakEntity, Window};
use jiff::Timestamp;
use overterm_disk::caches::{self, Clean};
use overterm_disk::census::Census;
use overterm_disk::checkout::Checkout;
use overterm_disk::cleaner::{Around as Looks, Asked, Cleaner, Outcome};
use overterm_disk::git::Git;
use overterm_disk::guard::Guard;
use overterm_disk::place::{Known, Place};
use overterm_disk::plan::Plan;
use overterm_disk::question::{Left, Question, left_out, moving, typing};
use overterm_disk::reclaim::{Item, LISTED_FOR, Policy, Source};
use overterm_disk::review;
use overterm_disk::system::{Computer, Os};
use overterm_disk::text;
use overterm_window::Confirmation;

use crate::around::{Around, Docker, Watching};
use crate::folders::{Folder, Ticked};
use crate::hands::Hands;
use crate::keys::NOTHING_CHOSEN;
use crate::making::{At, Row};
use crate::page::DiskPage;
use crate::reads::{Production, Reads};
use crate::rows::Section;

/// Why nothing was done, or not all.
pub(crate) enum No {
    /// The person said so.
    Asked,
    /// A line under the list is enough.
    Why(String),
    /// A title and what is below it, over the window.
    Told(String, String),
}

type Done = Result<Option<String>, No>;

/// What a look at the disk needs of the page: all of it is another thread's by
/// then.
const ON_DOCKERS: &str = "Clean Up on the Docker Page…";

#[derive(Clone)]
struct Scene {
    home: PathBuf,
    census: Census,
    guard: Guard,
    classes: Arc<dyn Git>,
    cleaner: Arc<Cleaner>,
    around: Arc<dyn Around>,
    docker: Docker,
    checkouts: Vec<PathBuf>,
    with_tabs: Vec<PathBuf>,
    production: Production,
}

impl Scene {
    fn known(&self) -> Known {
        Known::new(&Computer, &self.home, self.checkouts.iter().cloned())
    }

    /// Each is looked at, and those that may go are asked about in `words`.
    fn ask(
        &self,
        items: Vec<Item>,
        source: &Source,
        words: impl FnOnce(&Self, &Known, &[(Item, Place)], &[Left]) -> Question,
    ) -> Result<Asked, Vec<Left>> {
        let known = self.known();
        let paths: Vec<PathBuf> = items.iter().map(|it| it.path.clone()).collect();
        let folders: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let watching = Watching::over(&folders, &*self.around, &self.docker, &self.checkouts);
        let watch = |folder: &Path| Some(watching.live(folder));
        let git = &*self.classes;
        let looks = Looks { known: &known, git, watch: &watch };
        let ask = |may: &[(Item, Place)], left: &[Left]| words(self, &known, may, left);
        self.cleaner.ask_to_move(items, source, looks, ask)
    }

    /// One is looked at, to be deleted for good. Its name is typed each time.
    fn ask_to_delete(&self, row: &review::Row, source: &Source) -> Result<Asked, Left> {
        let known = self.known();
        let folders = [&*row.item.path];
        let watching = Watching::over(&folders, &*self.around, &self.docker, &self.checkouts);
        let watch = |folder: &Path| Some(watching.live(folder));
        let looks = Looks { known: &known, git: &*self.classes, watch: &watch };
        self.cleaner.ask_to_delete(row, source, looks)
    }

    /// The person said yes to it.
    fn go(&self, asked: &Asked) -> Outcome {
        // The window's box had it typed to the letter before it took a yes.
        let typed = asked.question().typed.clone().unwrap_or_default();
        let Some(agreed) = asked.agreed(&typed) else { return Outcome::default() };
        let known = self.known();
        let watching = Watching::anew(&*self.around, &self.docker, &self.checkouts);
        let watch = |folder: &Path| Some(watching.live(folder));
        let looks = Looks { known: &known, git: &*self.classes, watch: &watch };
        let outcome = self.cleaner.go(agreed, looks);
        if !outcome.gone.is_empty() {
            self.census.gone(&outcome.gone);
            self.guard.again();
        }
        outcome
    }

    /// What has to be typed before these go.
    fn typed(&self, known: &Known, source: &Source, may: &[(Item, Place)]) -> Option<String> {
        let of = |paths: &[PathBuf]| Known::new(&Computer, &self.home, paths.iter().cloned());
        // Only of those that something goes from: each is read for it.
        let theirs: HashSet<&Path> = may.iter().filter_map(|it| it.1.checkout()).collect();
        let marked = theirs.into_iter().filter(|it| (self.production)(it));
        let production: Vec<PathBuf> = marked.map(Path::to_owned).collect();
        let policy = Policy { os: Os::HERE, known, source };
        policy.typed(may, &of(&self.with_tabs), &of(&production))
    }
}

/// Several scans have one rule: they are listed, and in their checkout.
fn source_of(ticked: &Ticked) -> Option<Source> {
    let mut sources = ticked.readings.values().map(|it| it.source());
    let Source::Folders { mut root, mut volume, mut is_partial } = sources.next()? else {
        return None;
    };
    for source in sources {
        let Source::Folders { root: other, volume: its, is_partial: is_cut } = source else {
            continue;
        };
        while !other.starts_with(&root) {
            if !root.pop() {
                return None;
            }
        }
        volume = volume.filter(|it| Some(*it) == its);
        is_partial |= is_cut;
    }
    Some(Source::Folders { root, volume, is_partial })
}

/// `takes`: something goes after it, so Return isn't a yes.
fn confirmation(question: &Question, takes: bool) -> Confirmation {
    Confirmation {
        title: question.title.clone().into(),
        scope: Some(format!("This {} · {}", computer_word(), question.scope).into()),
        lines: question.detail.lines().map(|it| it.to_owned().into()).collect(),
        typed: question.typed.clone().map(Into::into),
        button: question.button.clone().into(),
        is_destructive: takes,
        ..Confirmation::default()
    }
}

pub(crate) fn computer_word() -> &'static str {
    match Os::HERE {
        Os::Mac => "Mac",
        _ => "computer",
    }
}

fn not_moved() -> String {
    format!("Not moved to the {}", Os::HERE.trash())
}

/// One errand, with all it needs of the page.
struct Run {
    page: WeakEntity<DiskPage>,
    reads: Reads,
    hands: Rc<dyn Hands>,
    scene: Scene,
    cx: AsyncWindowContext,
}

impl DiskPage {
    /// Why the checkout stays.
    pub(crate) fn stays(checkout: &Checkout) -> Option<String> {
        // Any window's can be: it is the app that removes one, not a window.
        Checkout { is_removable: true, ..checkout.clone() }.cant_be_removed()
    }

    /// The app's own removal, the same as from the board of tasks: it says what
    /// would be lost, and asks.
    fn remove_worktree(&mut self, checkout: &Checkout, window: &Window, cx: &mut Context<Self>) {
        let (path, name) = (checkout.path.clone(), checkout.name());
        self.run(window, cx, async move |run| {
            let (hands, folder) = (run.hands.clone(), path.clone());
            let removing = run.page.update_in(&mut run.cx, |page, window, cx| {
                page.said = None;
                page.window.update(cx, |it, cx| hands.remove_worktree(folder, it, window, cx))
            });
            let Ok(Ok(removing)) = removing else { return Err(No::Asked) };
            if !removing.await {
                return Err(No::Asked);
            }
            run.reads.census.gone(&[path]);
            run.reads.guard.again();
            let _ = run.page.update(&mut run.cx, |it, cx| it.list(cx));
            Ok(Some(format!("The worktree “{name}” is removed. Its branch stays.")))
        });
    }

    fn scene(&self) -> Scene {
        let of = |it: &&Checkout| !it.tabs.is_empty();
        let reads = self.reads.clone();
        Scene {
            home: reads.home,
            census: reads.census,
            guard: reads.guard,
            classes: reads.classes,
            cleaner: reads.cleaner,
            around: reads.around,
            docker: self.wished.docker.clone(),
            checkouts: self.known.iter().map(|it| it.path.clone()).collect(),
            with_tabs: self.known.iter().filter(of).map(|it| it.path.clone()).collect(),
            production: reads.production,
        }
    }

    /// ⌫: what is ticked, else what is chosen.
    pub(crate) fn remove(&mut self, window: &Window, cx: &mut Context<Self>) {
        match self.section {
            Section::Folders if !self.ticked.rows.is_empty() => self.review_ticked(window, cx),
            Section::Folders => self.move_chosen(window, cx),
            Section::Tools => self.clean(window, cx),
            Section::Volume => self.refuse(crate::volume::NO_ROWS, cx),
            Section::Agents => {
                self.refuse(
                    "Nothing here goes: its agent keeps it, for as long as the row says",
                    cx,
                );
            }
            Section::Grew => {
                self.refuse("Nothing goes from here: ↩ shows where the line is read", cx);
            }
            Section::Checkouts => {
                let checkout = self.chosen_checkout().cloned();
                let why = match checkout {
                    Some(checkout) => match Self::stays(&checkout) {
                        Some(why) => why,
                        None => return self.remove_worktree(&checkout, window, cx),
                    },
                    None if self.part().listing.chosen.is_empty() => NOTHING_CHOSEN.to_owned(),
                    None => "⌫ removes one worktree: not for this row".to_owned(),
                };
                self.refuse(why, cx);
            }
        }
    }

    /// The one chosen folder. Several are ticked, so that each is meant.
    pub(crate) fn move_chosen(&mut self, window: &Window, cx: &mut Context<Self>) {
        const SEVERAL: &str = "Tick each of them with x, then ⌫ reviews them together";
        match self.chosen_one(|it| it.refusal.as_ref(), SEVERAL) {
            Ok(ticked) => self.review(ticked, window, cx),
            Err(why) => self.refuse(why, cx),
        }
    }

    /// The one chosen folder, gone at once and for good: build output alone. What is
    /// ticked isn't meant.
    pub(crate) fn delete_chosen(&mut self, window: &Window, cx: &mut Context<Self>) {
        const SEVERAL: &str = "One folder at a time is deleted permanently";
        let ticked = match self.chosen_one(|it| it.no_delete.as_ref(), SEVERAL) {
            Ok(ticked) => ticked,
            Err(why) => return self.refuse(why, cx),
        };
        if self.reads_old_again(&ticked, "delete it again", cx) {
            return;
        }
        let (Some(source), Some(row)) = (source_of(&ticked), ticked.rows.into_iter().next()) else {
            return;
        };
        self.run(window, cx, async move |run| run.delete(row, source).await);
    }

    /// With its reading. The error is why not.
    fn chosen_one(
        &self,
        refusal: impl Fn(&Folder) -> Option<&String>,
        several: &str,
    ) -> Result<Ticked, String> {
        let reading = self.opened_folder().map(|it| it.reading.clone()).ok_or(NOTHING_CHOSEN)?;
        match self.chosen_folders()[..] {
            [] => Err(NOTHING_CHOSEN.to_owned()),
            [one] => match (refusal(one), one.row.review(&reading)) {
                (Some(why), _) => Err(why.clone()),
                (None, None) => Err("Not for this row".to_owned()),
                (None, Some(row)) => {
                    let root = reading.scan.path.clone();
                    Ok(Ticked { rows: vec![row], readings: HashMap::from([(root, reading)]) })
                }
            },
            _ => Err(several.to_owned()),
        }
    }

    pub(crate) fn review_ticked(&mut self, window: &Window, cx: &mut Context<Self>) {
        let ticked =
            Ticked { rows: self.ticked.rows.clone(), readings: self.ticked.readings.clone() };
        self.review(ticked, window, cx);
    }

    /// What was read long ago is read again before anything of it goes.
    fn reads_old_again(&mut self, ticked: &Ticked, then: &str, cx: &mut Context<Self>) -> bool {
        let is_old = |at: Timestamp| Timestamp::now().duration_since(at) > LISTED_FOR;
        let old = ticked.readings.iter().filter(|(_, it)| is_old(it.scan.at));
        let old: Vec<PathBuf> = old.map(|(root, _)| root.clone()).collect();
        old.iter().for_each(|root| self.read_again(root));
        if !old.is_empty() {
            let why = "Reading it again first: its scan is older than 10 minutes. Then";
            self.refuse(format!("{why} {then}"), cx);
        }
        !old.is_empty()
    }

    fn review(&mut self, ticked: Ticked, window: &Window, cx: &mut Context<Self>) {
        if self.reads_old_again(&ticked, "⌫ again", cx) {
            return;
        }
        let Some(source) = source_of(&ticked) else { return };
        self.run(window, cx, async move |run| run.review(ticked, source).await);
    }

    /// Docker's own goes by its page, which lists it and has the engine's guards.
    fn clean_docker(&self, window: &Window, cx: &mut Context<Self>) {
        let (hands, workspace) = (self.hands.clone(), self.window.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| hands.clean_docker(it, window, cx));
        });
    }

    /// What Clean does to each of the chosen tools' caches.
    pub(crate) fn clean(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.section != Section::Tools {
            return self.refuse("c cleans a tool’s cache: select one in Tools (2)", cx);
        }
        let is_off = self.reads.cleaner.is_off();
        let chosen = self.chosen_tools();
        match &chosen[..] {
            [] => self.refuse(NOTHING_CHOSEN, cx),
            [one] => match &one.cache.clean {
                Clean::Look(_) => self.look_in_downloads(cx),
                Clean::Nothing(why) => self.refuse(why.clone(), cx),
                Clean::Docker => self.clean_docker(window, cx),
                Clean::Command { .. } | Clean::Trash(_) if let Some(why) = is_off => {
                    self.refuse(why, cx);
                }
                Clean::Command { .. } => {
                    let row = one.clone();
                    self.run(window, cx, async move |run| run.type_one(row).await);
                }
                Clean::Trash(paths) => {
                    if let Some(why) = self.reads.meter.busy(&one.cache.id) {
                        return self.refuse(format!("{}: {why}", one.cache.name), cx);
                    }
                    let (row, paths) = (one.clone(), paths.clone());
                    self.run(window, cx, async move |run| run.move_one(row, paths).await);
                }
            },
            all if all.iter().all(|it| it.cache.clean == Clean::Docker) => {
                self.clean_docker(window, cx);
            }
            all => {
                if let Some(why) = is_off {
                    return self.refuse(why, cx);
                }
                let plan = self.plan(all);
                if let Some(why) = plan.unavailable() {
                    return self.refuse(why, cx);
                }
                self.run(window, cx, async move |run| run.clean_all(plan).await);
            }
        }
    }

    pub(crate) fn chosen_tools(&self) -> Vec<caches::Row> {
        let of = |it: &Row| match it {
            Row::Tool(row) => Some((**row).clone()),
            _ => None,
        };
        self.chosen_rows().into_iter().filter_map(of).collect()
    }

    /// What Clean is called for the chosen tools, and why it can't be done.
    pub(crate) fn about_cleaning(&self) -> (String, Option<String>) {
        let chosen = self.chosen_tools();
        let is_off = self.reads.cleaner.is_off();
        let (title, why) = match &chosen[..] {
            [one] => match (&one.cache.clean, one.next_command()) {
                (Clean::Look(_), _) => return ("Look in Downloads".to_owned(), None),
                (Clean::Nothing(why), _) => ("Clean".to_owned(), Some(why.clone())),
                (Clean::Docker, _) => return (ON_DOCKERS.to_owned(), None),
                (Clean::Command { .. }, Some((_, true))) => {
                    ("Dry Run in a New Tab…".to_owned(), None)
                }
                (Clean::Command { .. }, _) => ("Clean in a New Tab…".to_owned(), None),
                (Clean::Trash(_), _) => {
                    let title = format!("Move to {}…", Os::HERE.trash());
                    (title, self.reads.meter.busy(&one.cache.id))
                }
            },
            all => {
                let plan = self.plan(all);
                (plan.menu(), plan.unavailable())
            }
        };
        (title, is_off.or(why))
    }

    pub(crate) fn plan(&self, rows: &[caches::Row]) -> Plan {
        let busy =
            |it: &caches::Row| Some((it.cache.id.clone(), self.reads.meter.busy(&it.cache.id)?));
        let busy: HashMap<String, String> = rows.iter().filter_map(busy).collect();
        Plan::new(&rows.iter().collect::<Vec<_>>(), &busy)
    }

    fn run(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        does: impl AsyncFnOnce(&mut Run) -> Done + 'static,
    ) {
        if std::mem::replace(&mut self.is_acting, true) {
            return self.refuse("One is being asked about already", cx);
        }
        self.done = None;
        self.said = Some("Looking at it once more…".to_owned());
        cx.notify();
        let (reads, hands, scene) = (self.reads.clone(), self.hands.clone(), self.scene());
        // To its end, even where the page goes away meanwhile.
        let work = cx.spawn_in(window, async move |page, cx| {
            let mut run = Run { page: page.clone(), reads, hands, scene, cx: cx.clone() };
            let done = does(&mut run).await;
            let is_there = page.update(cx, |it, cx| {
                it.is_acting = false;
                (it.said, it.done) = match &done {
                    Ok(said) => (None, said.clone()),
                    Err(No::Why(why)) => (Some(why.clone()), None),
                    Err(No::Asked | No::Told(..)) => (None, None),
                };
                cx.notify();
                it.is_shown
            });
            let told = match done {
                Err(No::Told(title, why)) => Some((title, why)),
                Err(No::Why(why)) if !is_there.unwrap_or(false) => {
                    Some(("It wasn’t done".to_owned(), why))
                }
                _ => None,
            };
            let Some((title, why)) = told else { return };
            let answer = cx.update(|window, cx| {
                window.prompt(PromptLevel::Info, &title, Some(&why), &["OK"], cx)
            });
            // Until it is read.
            if let Ok(answer) = answer {
                let _ = answer.await;
            }
        });
        work.detach();
    }
}

impl Run {
    /// Away from the interface: it reads the disk, and waits for git.
    async fn away<R: Send + 'static>(
        &mut self,
        does: impl FnOnce(&Scene) -> R + Send + 'static,
    ) -> R {
        let scene = self.scene.clone();
        self.cx.background_executor().spawn(async move { does(&scene) }).await
    }

    async fn ask(&mut self, question: &Question, takes: bool) -> Result<(), No> {
        let (says, answer) = oneshot::channel();
        let asks = confirmation(question, takes);
        let asked = self.page.update_in(&mut self.cx, |page, window, cx| {
            page.said = None;
            cx.notify();
            let answered = move |yes, _: &mut Window, _: &mut App| {
                let _ = says.send(yes);
            };
            page.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx))
        });
        match (asked, answer.await) {
            (Ok(Ok(())), Ok(true)) => Ok(()),
            _ => Err(No::Asked),
        }
    }

    /// The person agreed to it: done, what is left is said over the window.
    async fn go(&mut self, asked: Asked) -> Outcome {
        let outcome = self.away(move |scene| scene.go(&asked)).await;
        let gone: HashSet<PathBuf> = outcome.gone.iter().cloned().collect();
        let _ = self.page.update(&mut self.cx, |it, cx| {
            it.ticked.rows.retain(|it| !gone.contains(&it.item.path));
            it.ticked.readings.retain(|root, _| it.ticked.rows.iter().any(|row| row.scan == *root));
            it.follow_ticked();
            let is_gone = |at: &At| matches!(at, At::Folder(_, path) if gone.contains(path));
            it.part_mut().listing.chosen.keep(|at| !is_gone(at));
            it.make(cx);
            cx.notify();
        });
        outcome
    }

    /// Said over the window, where something stayed: a line may be missed.
    fn told(&mut self, outcome: &Outcome, said: Option<String>) -> Done {
        let left = outcome.said(&self.reads.home);
        if left.is_empty() {
            return Ok(said);
        }
        let title = if outcome.gone.is_empty() {
            not_moved()
        } else {
            format!("Not everything went to the {}", Os::HERE.trash())
        };
        Err(No::Told(title, left.join("\n")))
    }

    fn left(&self, left: &[Left]) -> No {
        No::Told(not_moved(), left_out(left, &self.reads.home).join("\n"))
    }

    async fn review(&mut self, ticked: Ticked, source: Source) -> Done {
        let sizes: HashMap<PathBuf, u64> = ticked
            .rows
            .iter()
            .map(|it| (it.item.path.clone(), it.item.size.unwrap_or(0)))
            .collect();
        let asked = self.away(move |scene| {
            let items = review::outermost(&ticked.rows).into_iter().map(|it| it.item.clone());
            let items: Vec<Item> = items.collect();
            let own = source.clone();
            scene.ask(items, &source, move |scene, known, may, left| {
                let is_asked = |it: &review::Row| may.iter().any(|(item, _)| *item == it.item);
                let mut those = ticked;
                those.rows.retain(is_asked);
                let typed = scene.typed(known, &own, may);
                let on = (Os::HERE, &*scene.home);
                review::question(&those.rows, those.frees(), typed, left, on)
            })
        });
        let asked = asked.await.map_err(|left| self.left(&left))?;
        self.ask(asked.question(), true).await?;
        let outcome = self.go(asked).await;
        let size: u64 = outcome.gone.iter().filter_map(|it| sizes.get(it)).sum();
        let what = match &outcome.gone[..] {
            [one] => format!("“{}”", text::name(one)),
            all => format!("{} folders", all.len()),
        };
        let trash = Os::HERE.trash();
        let said = format!(
            "{what} moved to the {trash} — {} in the {trash} until it is emptied.",
            text::size(size)
        );
        self.told(&outcome, Some(said))
    }

    async fn delete(&mut self, row: review::Row, source: Source) -> Done {
        const NOT: &str = "Not deleted";
        let own = row.clone();
        let asked = self.away(move |scene| scene.ask_to_delete(&own, &source)).await;
        let asked = asked.map_err(|left| {
            No::Told(NOT.to_owned(), left_out(&[left], &self.reads.home).join("\n"))
        })?;
        self.ask(asked.question(), true).await?;
        let outcome = self.go(asked).await;
        let left = outcome.said(&self.reads.home);
        if left.is_empty() {
            let frees = row.frees.map(|it| format!(" — about {} freed", text::size(it)));
            let frees = frees.unwrap_or_default();
            return Ok(Some(format!("“{}” is deleted{frees}.", text::name(&row.item.path))));
        }
        // How much of it is left is for a new reading to say.
        let _ = self.page.update(&mut self.cx, |it, _| it.read_again(&row.scan));
        self.reads.guard.again();
        let title = if outcome.partly.is_empty() { NOT } else { "Only partly deleted" };
        Err(No::Told(title.to_owned(), left.join("\n")))
    }

    /// Typed, and left for the person's Return.
    async fn type_line(&mut self, line: String) -> Result<(), No> {
        let hands = self.hands.clone();
        let typed = self.page.update_in(&mut self.cx, |page, window, cx| {
            page.window.update(cx, |it, cx| hands.type_in_new_tab(line, it, window, cx))
        });
        typed.ok().and_then(Result::ok).ok_or(No::Asked)
    }

    async fn type_one(&mut self, row: caches::Row) -> Done {
        let Some((line, is_dry)) = row.next_command() else { return Ok(None) };
        let (name, frees) = (row.cache.name.clone(), row.could_go_text());
        self.ask(&typing(&name, line, &row.cache.note, is_dry, frees.as_deref()), false).await?;
        self.type_line(line.to_owned()).await?;
        self.reads.meter.typed(&row.cache.id, is_dry);
        Ok(Some(match is_dry {
            true => format!(
                "{name}: its dry run is typed in a new tab — press Return there; Clean again types \
                 the command itself."
            ),
            false => format!(
                "{name}: typed in a new tab, not run — press Return there, then Measure Again."
            ),
        }))
    }

    async fn move_one(&mut self, row: caches::Row, paths: Vec<PathBuf>) -> Done {
        let name = row.cache.name.clone();
        let id = row.cache.id.clone();
        let asked = self.away(move |scene| {
            let items = caches::items(&Computer, &paths, Timestamp::now());
            let whole = row.size.filter(|_| row.is_whole() && items.len() == paths.len());
            scene.ask(items, &Source::Caches, |scene, _, may, left| {
                let paths: Vec<&Path> = may.iter().map(|(item, _)| &*item.path).collect();
                let title =
                    format!("Move “{}” to the {}?", text::shown(&row.cache.name), Os::HERE.trash());
                // Without those that stay, nobody knows how much it is.
                let size = whole.filter(|_| left.is_empty());
                moving(title, &paths, size, &row.cache.note, left, (Os::HERE, &scene.home))
            })
        });
        let asked = match asked.await {
            Ok(asked) => asked,
            Err(left) if left.is_empty() => {
                self.reads.meter.again_one(&id);
                return Err(No::Why(format!("{name}: nothing of it is there any more")));
            }
            Err(left) => return Err(self.left(&left)),
        };
        self.ask(asked.question(), true).await?;
        self.busy(std::slice::from_ref(&id))?;
        let outcome = self.go(asked).await;
        self.reads.meter.again_one(&id);
        let said = format!("{name}: {}", moved(outcome.gone.len()));
        self.told(&outcome, Some(said))
    }

    /// A feature may have begun to use it while the question stood.
    fn busy(&self, ids: &[String]) -> Result<(), No> {
        let busy = ids.iter().find_map(|id| self.reads.meter.busy(id));
        busy.map_or(Ok(()), |why| Err(No::Told(not_moved(), why)))
    }

    /// One question for all of them: the commands go into one new tab, the
    /// folders to the trash.
    async fn clean_all(&mut self, plan: Plan) -> Done {
        let paths = plan.paths();
        let words = plan.clone();
        let asked = self.away(move |scene| {
            let on = (Os::HERE, &*scene.home);
            if paths.is_empty() {
                return (words.question(&[], on), words, None);
            }
            let items = caches::items(&Computer, &paths, Timestamp::now());
            let mut said = None;
            let asked = scene.ask(items, &Source::Caches, |_, _, _, left| {
                let plan = words.clone().without(left);
                let question = plan.question(left, on);
                said = Some(plan);
                question
            });
            match (asked, said) {
                (Ok(asked), Some(plan)) => (asked.question().clone(), plan, Some(asked)),
                (Ok(_), None) => (words.question(&[], on), words, None),
                (Err(left), _) => {
                    let plan = words.without(&left);
                    (plan.question(&left, on), plan, None)
                }
            }
        });
        let (question, plan, asked) = asked.await;
        if !plan.acts() || (plan.typed.is_empty() && asked.is_none()) {
            return Err(No::Told(not_moved(), question.detail));
        }
        self.ask(&question, asked.is_some()).await?;
        let mut said = Vec::new();
        if let Some(line) = plan.line() {
            self.type_line(line).await?;
            for one in &plan.typed {
                self.reads.meter.typed(&one.id, one.is_dry_run);
            }
            said.extend(plan.typed_said());
        }
        let Some(asked) = asked else { return Ok(Some(said.join(" "))) };
        let ids: Vec<String> = plan.moved.iter().map(|it| it.id.clone()).collect();
        self.busy(&ids)?;
        let outcome = self.go(asked).await;
        ids.iter().for_each(|id| self.reads.meter.again_one(id));
        said.push(moved(outcome.gone.len()));
        self.told(&outcome, Some(said.join(" ")))
    }
}

fn moved(count: usize) -> String {
    let (items, trash) = (text::count(count as u64, "item", "items"), Os::HERE.trash());
    format!("{items} moved to the {trash} — the space comes back once it is emptied.")
}
