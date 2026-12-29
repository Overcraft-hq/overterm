//! A file of a checkout that is a manifest, in the tab that it is written in: what the
//! cluster knows of its fields, what would become of its objects there, and Apply.
//!
//! - **A checkout that is bound to a cluster**, and no other. A file that names no object is
//!   left as it is, and so is one of a checkout that nobody bound.
//! - **Opening one asks no cluster anything.** That begins with a press, with a word that is
//!   typed, or with the pointer over one.
//! - **What is applied is the text that was tried**, all of it after one question, by the same
//!   way as every other change ([`crate::changing`]).
//!
//! It draws the editor's pane itself, for its bar stands over it and the difference in its
//! place.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, App, Context as Cx, Entity, FocusHandle, Focusable, KeyDownEvent, SharedString,
    Subscription, Task, UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px,
    uniform_list,
};
use overterm_editor::{Completion, EditorEvent, EditorPane, Hover, Knower, Knows, Rope};
use overterm_field::here;
use overterm_kube::change::{Act, Asked, Change, READ_ONLY, Tried, named, spoken, summed};
use overterm_kube::{Context, Fate, Trial};
use overterm_kube_detail::docs::fields;
use overterm_kube_detail::history::compare::{Change as Of, Line};
use overterm_kube_gitops::binding::Binding;
use overterm_window::{ChromeTheme, Confirmation, Workspace, push};

use crate::changing::{BUSY, OFF, WRITTEN, in_context};
use crate::clusters::Clusters;
use crate::detail::view::{alone, bar, failed, wrong};
use crate::detail::{history, text};
use crate::docs::Fields;
use crate::explain::marks;
use crate::rail::top_of;
use crate::{kubectl, remembered};

const NOTHING: &str = "By what the server says, every object would be as it is.";
const CHANGED: &str = "The text changed while it was tried: try it again.";
const KUSTOMIZED: &str = "A kustomization isn't rendered here: kubectl kustomize fetches what it \
                          names from elsewhere, and can't be kept from it. In a terminal: kubectl \
                          apply -k";
const NOT_SAID: &str = "It isn't known whether it was done: compare it again.";
const NOT_ASKED: &str = "Nothing was changed: another question is open.";

/// Which checkout it is in, once that is known: for who is asked while somebody types too.
type Checkout = Rc<RefCell<Option<String>>>;

pub struct Manifest {
    clusters: Entity<Clusters>,
    file: PathBuf,
    pane: Entity<EditorPane>,
    checkout: Checkout,
    /// Whether its checkout was looked for in the bindings as their file has them.
    is_looked_for: bool,
    looking: Option<Task<()>>,
    is: Is,
    marks: Option<Task<()>>,
    theme: ChromeTheme,
    tried: Option<Shown>,
    pub(crate) says: Option<String>,
    changing: Option<Task<()>>,
    focus: FocusHandle,
    _hears: [Subscription; 3],
}

/// What its text is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    /// Of something else.
    Other,
    Manifest,
    Kustomization,
}

/// What came of the last trial, while that is what shows.
struct Shown {
    context: Context,
    trials: Vec<Trial>,
    rows: Rc<Vec<Row>>,
    widest: usize,
    scroll: UniformListScrollHandle,
}

enum Row {
    Object(String),
    Line(Line),
}

impl Row {
    fn len(&self) -> usize {
        match self {
            Self::Object(it) => it.len(),
            Self::Line(it) => it.text.len(),
        }
    }
}

/// `+3 −1`.
fn counted(tried: &Tried) -> String {
    let count = |of| tried.lines.iter().filter(|it| it.change == of).count();
    format!("+{} −{}", count(Of::Added), count(Of::Removed))
}

impl Shown {
    fn new(context: Context, trials: Vec<Trial>) -> Self {
        let mut rows = Vec::new();
        for it in &trials {
            let Fate::Tried(tried) = &it.fate else { continue };
            let what = match (it.changes(), tried.asked.is_new()) {
                (false, _) => "stays as it is".into(),
                (true, true) => "is new".into(),
                (true, false) => counted(tried),
            };
            rows.push(Row::Object(format!("{} {what}", it.object)));
            if it.changes() {
                rows.extend(tried.lines.iter().cloned().map(Row::Line));
            }
        }
        let widest = text::widest(rows.iter().map(Row::len));
        let scroll = UniformListScrollHandle::new();
        Self { context, trials, rows: Rc::new(rows), widest, scroll }
    }

    fn changes(&self) -> usize {
        self.trials.iter().filter(|it| it.changes()).count()
    }

    fn has_failed(&self) -> bool {
        self.trials.iter().any(|it| matches!(it.fate, Fate::Failed(_)))
    }

    /// What is said of those that aren't applied, and of who else sets the others: whether
    /// that is a fault, and the words.
    fn words(&self) -> Vec<(bool, String)> {
        let mut words = Vec::new();
        for Trial { object, fate } in &self.trials {
            match fate {
                Fate::Tried(it) => {
                    words.extend(
                        it.asked.tells().iter().map(|it| (false, format!("{object}: {it}"))),
                    );
                }
                Fate::Left(why) => words.push((false, format!("{object} is left out. {why}"))),
                Fate::Waits(why) => words.push((false, format!("{object} waits. {why}"))),
                Fate::Failed(why) => words.push((true, format!("{object}: {why}"))),
            }
        }
        words
    }
}

/// It goes by the checkout's binding as that is when somebody types.
struct Known {
    clusters: WeakEntity<Clusters>,
    checkout: Checkout,
}

impl Known {
    fn fields(&self, cx: &App) -> Option<Fields> {
        let clusters = self.clusters.upgrade()?;
        let (_, context) = bound(clusters.read(cx), self.checkout.borrow().as_deref()?)?;
        Some(Fields { clusters: self.clusters.clone(), context: context? })
    }
}

impl Knows for Known {
    fn offers(&self, text: &Rope, caret: usize, cx: &mut App) -> Task<Vec<Completion>> {
        let fields = self.fields(cx);
        fields.map_or_else(|| Task::ready(Vec::new()), |it| it.offers(text, caret, cx))
    }

    fn says(&self, text: &Rope, at: usize, is_asked: bool, cx: &mut App) -> Task<Option<Hover>> {
        let fields = self.fields(cx);
        fields.map_or_else(|| Task::ready(None), |it| it.says(text, at, is_asked, cx))
    }
}

/// What the checkout is bound to, and the context of that name where there is one.
fn bound(clusters: &Clusters, checkout: &str) -> Option<(Binding, Option<Context>)> {
    let binding = clusters.options().is_on.then(|| clusters.bindings.of(checkout))??;
    Some((binding.clone(), clusters.contexts.get(&binding.context).cloned()))
}

/// What a file's editor is to be made with, before there is one: `None` for a file that is
/// no YAML.
pub struct Begins {
    file: PathBuf,
    clusters: Entity<Clusters>,
    checkout: Checkout,
    pub knower: Knower,
}

impl Begins {
    pub fn of(file: &Path, clusters: &Entity<Clusters>) -> Option<Self> {
        let ending = file.extension()?.to_str()?.to_lowercase();
        if !matches!(&*ending, "yaml" | "yml") {
            return None;
        }
        let checkout = Checkout::default();
        let known = Known { clusters: clusters.downgrade(), checkout: checkout.clone() };
        let (file, clusters) = (file.to_owned(), clusters.clone());
        Some(Self { file, clusters, checkout, knower: Knower(Rc::new(known)) })
    }

    pub fn with(
        self,
        pane: &Entity<EditorPane>,
        theme: ChromeTheme,
        cx: &mut App,
    ) -> Entity<Manifest> {
        let Self { file, clusters, checkout, .. } = self;
        cx.new(|cx| {
            let hears = cx.subscribe(pane, |this: &mut Manifest, _, event, cx| {
                if matches!(event, EditorEvent::Opened | EditorEvent::Changed) {
                    // It is of another text.
                    (this.tried, this.says) = (None, None);
                    this.reads(cx);
                    cx.notify();
                }
            });
            let sees = cx.observe(&clusters, |this, _, cx| {
                this.looks(cx);
                this.still_there(cx);
                this.marks(cx);
                cx.notify();
            });
            let docs = clusters.read(cx).docs.clone();
            let learns = cx.observe(&docs, |this, _, cx| this.marks(cx));
            let mut this = Manifest {
                clusters,
                file,
                pane: pane.clone(),
                checkout,
                is_looked_for: false,
                looking: None,
                is: Is::Other,
                marks: None,
                theme,
                tried: None,
                says: None,
                changing: None,
                focus: cx.focus_handle(),
                _hears: [hears, sees, learns],
            };
            this.reads(cx);
            this
        })
    }
}

impl Manifest {
    /// Why it can't go to another window just now: a question would come up in this one.
    pub fn stays(&self) -> Option<&'static str> {
        self.changing.is_some().then_some("is being compared with its cluster, or applied")
    }

    pub fn set_theme(&mut self, theme: ChromeTheme, cx: &mut Cx<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Its text was saved to another file, which is this one from now on.
    pub fn is_elsewhere(&mut self, file: &Path, cx: &mut Cx<Self>) {
        self.file = file.to_owned();
        *self.checkout.borrow_mut() = None;
        (self.tried, self.says, self.looking) = (None, None, None);
        self.reads(cx);
        cx.notify();
    }

    fn bound(&self, cx: &App) -> Option<(Binding, Option<Context>)> {
        bound(self.clusters.read(cx), self.checkout.borrow().as_deref()?)
    }

    /// What the text is by now, and the marks in it.
    fn reads(&mut self, cx: &mut Cx<Self>) {
        let pane = self.pane.read(cx);
        if pane.is_reading() {
            return;
        }
        let (text, name) = (pane.text().clone(), self.file.file_stem().map(ToOwned::to_owned));
        let is = cx.background_executor().spawn(async move {
            let kinds: Vec<_> =
                fields::parts(&text.to_string()).iter().filter_map(fields::Part::named).collect();
            let is_one = kinds.iter().any(|it| it.group == "kustomize.config.k8s.io");
            // It needn't say what it is.
            if is_one || kinds.is_empty() && name.is_some_and(|it| it == "kustomization") {
                Is::Kustomization
            } else if kinds.is_empty() {
                Is::Other
            } else {
                Is::Manifest
            }
        });
        self.marks = Some(cx.spawn(async move |this, cx| {
            let is = is.await;
            let _ = this.update(cx, |this, cx| {
                if this.is != is {
                    this.is = is;
                    cx.notify();
                }
                this.looks(cx);
                this.marks(cx);
            });
        }));
    }

    /// Which checkout it is in, and whether that one is bound. The kubeconfigs are read for
    /// one that is.
    fn looks(&mut self, cx: &mut Cx<Self>) {
        let clusters = self.clusters.read(cx);
        if !clusters.options().is_on {
            self.is_looked_for = false;
            return;
        }
        let is_known = self.checkout.borrow().is_some();
        let is_over = self.is_looked_for && (is_known || !clusters.is_read);
        if self.is == Is::Other || self.looking.is_some() || is_over {
            return;
        }
        let (platform, file) = (clusters.platform().clone(), self.file.clone());
        let is_unread = !clusters.is_read;
        let looks = cx.background_executor().spawn(async move {
            let top = top_of(file.parent()?, &platform)?.to_string_lossy().into_owned();
            let bindings = is_unread.then(|| remembered::bindings(&platform).unwrap_or_default());
            let is_bound = bindings.is_some_and(|it| it.of(&top).is_some());
            Some((top, is_bound))
        });
        self.looking = Some(cx.spawn(async move |this, cx| {
            let found = looks.await;
            let read = this.update(cx, |this, cx| {
                let (top, is_bound) = found.unzip();
                *this.checkout.borrow_mut() = Some(top.unwrap_or_default());
                let clusters = this.clusters.clone();
                let is_wanted = is_bound == Some(true) && !clusters.read(cx).is_read;
                is_wanted.then(|| clusters.update(cx, |it, cx| it.look_once(cx))).flatten()
            });
            if let Ok(Some(read)) = read {
                read.await;
            }
            let _ = this.update(cx, |this, cx| {
                (this.looking, this.is_looked_for) = (None, true);
                this.marks(cx);
                cx.notify();
            });
        }));
    }

    /// The difference is with the cluster that the checkout was bound to then.
    fn still_there(&mut self, cx: &App) {
        let context = self.bound(cx).and_then(|it| it.1);
        let is_it = |it: &mut Shown| {
            context.as_ref().is_none_or(|context| {
                it.context.name != context.name || !it.context.is_same_way(context)
            })
        };
        self.tried.take_if(is_it);
    }

    fn marks(&mut self, cx: &mut Cx<Self>) {
        // Nothing was said of a file that isn't one.
        let Some((_, Some(context))) = self.bound(cx).filter(|_| self.is == Is::Manifest) else {
            return;
        };
        let docs = self.clusters.read(cx).docs.clone();
        self.marks = Some(marks(&self.pane, &docs, &context, cx));
    }

    #[cfg(test)]
    pub(crate) fn knower(&self) -> Knower {
        let (clusters, checkout) = (self.clusters.downgrade(), self.checkout.clone());
        Knower(Rc::new(Known { clusters, checkout }))
    }

    fn say(&mut self, words: impl Into<String>, cx: &mut Cx<Self>) {
        self.says = Some(words.into());
        cx.notify();
    }

    /// Has the server say what would become of each object, and shows that; with `asks`, the
    /// person is asked then whether it is to be done.
    pub(crate) fn tries(&mut self, asks: bool, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let Some((binding, _)) = self.bound(cx) else { return };
        let text = self.pane.read(cx).text().clone();
        self.tried = None;
        self.say(format!("Comparing it with {}: nothing is changed by it…", binding.context), cx);
        // Nobody may have looked at the kubeconfigs for a while.
        let read = self.clusters.update(cx, |it, cx| it.read_through(cx));
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let is_read = read.await;
            let begun = this.update(cx, |this, cx| {
                if !is_read {
                    return Err(WRITTEN.to_owned());
                }
                let ways = this.clusters.read(cx).ways().cloned().ok_or(OFF)?;
                let (binding, context) =
                    this.bound(cx).ok_or("The checkout isn't bound any more.")?;
                let none =
                    || format!("There is no context {} in your kubeconfigs.", binding.context);
                let context = context.ok_or_else(none)?;
                let tries = ways.tries_all(&context, &binding.namespace, text.to_string());
                Ok((context, cx.background_executor().spawn(tries)))
            });
            let tried = match begun {
                Ok(Ok((context, tries))) => tries.await.map(|it| (context, it)),
                Ok(Err(why)) => Err(why),
                Err(_) => return,
            };
            here::update(&this, cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                cx.notify();
                if *this.pane.read(cx).text() != text {
                    return this.say(CHANGED, cx);
                }
                match tried {
                    Ok((context, trials)) => {
                        this.tried = Some(Shown::new(context, trials));
                        this.still_there(cx);
                        window.focus(&this.focus, cx);
                        if asks {
                            this.asks(window, cx);
                        }
                    }
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }

    /// Asks whether what shows is to be done, where it can be.
    fn asks(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(shown) = &self.tried else { return };
        if shown.has_failed() {
            return self.say("Nothing is applied before what is in red is put right.", cx);
        }
        let changes = shown.trials.iter().filter(|it| it.changes());
        let asked: Vec<_> = changes
            .filter_map(|it| match &it.fate {
                Fate::Tried(it) => Some((it.asked.clone(), counted(it))),
                _ => None,
            })
            .collect();
        if asked.is_empty() {
            return self.say("There is nothing to apply.", cx);
        }
        let workspace = window.root::<Workspace>().flatten();
        let workspace = workspace.filter(|it| it.read(cx).confirmation(cx).is_none());
        let Some(workspace) = workspace else { return self.say(NOT_ASKED, cx) };
        let asks = self.question(shown, &asked, cx);
        let asked: Vec<_> = asked.into_iter().map(|it| it.0).collect();
        let this = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |it, cx| match yes {
                true => it.does(asked, window, cx),
                false => it.say("Nothing was changed.", cx),
            });
        };
        workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Each object is in it, with how much of it changes. On production the one's name is
    /// typed, and of several how many they are, for no name is that of all of them.
    fn question(&self, shown: &Shown, asked: &[(Asked, String)], cx: &App) -> Confirmation {
        let (first, many) = (&asked[0].0, asked.len());
        let name = self.pane.read(cx).name();
        let is_forced = asked.iter().any(|it| it.0.change() == Change::Apply { forced: true });
        let mut namespaces: Vec<_> =
            asked.iter().map(|it| it.0.place().namespace.as_deref()).collect();
        namespaces.sort_unstable();
        namespaces.dedup();
        let at = match namespaces[..] {
            [None] => "cluster-wide".to_owned(),
            [Some(one)] => format!("namespace {one}"),
            _ => format!("{} namespaces", namespaces.iter().flatten().count()),
        };
        let mut lines = vec![
            "The server tried it just now; one that has changed since stays as it is, and so does \
             what comes after it."
                .to_owned(),
        ];
        lines.extend(asked.iter().map(|(it, counted)| match it.is_new() {
            true => format!("  {} is made", spoken(it.place())),
            false => format!("  {} {counted}", spoken(it.place())),
        }));
        lines.extend(shown.words().into_iter().map(|it| it.1));
        let is_unsaved = self.pane.read(cx).is_unsaved();
        if is_unsaved {
            lines.push("The text is applied as it is in the editor: the file isn't saved.".into());
        }
        let mut notes: Vec<_> = asked.iter().filter_map(|it| it.0.note()).collect();
        notes.dedup();
        lines.extend(notes.into_iter().map(ToOwned::to_owned));
        if !is_unsaved && many == shown.trials.len() {
            let namespace = self.bound(cx).map(|it| it.0.namespace);
            let line =
                kubectl::apply(&first.context().name, namespace.as_deref(), is_forced, &name);
            lines.push(format!("Equals: {line}"));
        }
        let (what, typed) = match asked {
            [(one, _)] => (spoken(one.place()), one.place().name.clone()),
            _ => (format!("{many} objects of {name}"), many.to_string()),
        };
        let button = if is_forced { "Take Over and Apply" } else { "Apply" };
        Confirmation {
            title: format!("Apply {what}?").into(),
            lines: lines.into_iter().map(SharedString::from).collect(),
            typed: first.wants_the_name().then(|| typed.into()),
            button: button.into(),
            is_destructive: is_forced,
            ..in_context(first.context(), &at)
        }
    }

    /// **The one place where a yes is one** for a file: the answer to the question, by a
    /// person.
    fn does(&mut self, asked: Vec<Asked>, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let Some(context) = asked.first().map(|it| it.context().name.clone()) else { return };
        let names: Vec<_> = asked.iter().map(|it| named(it.place())).collect();
        let confirmed = asked.into_iter().map(|it| it.person_said_yes()).collect();
        self.say(format!("On its way to {context}…"), cx);
        // Somebody may have written another context meanwhile.
        let read = self.clusters.update(cx, |it, cx| it.read_now(cx));
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let is_read = read.await;
            let turn = this.update(cx, |this, cx| {
                if !is_read {
                    return Err(WRITTEN.to_owned());
                }
                let ways = this.clusters.read(cx).ways().cloned().ok_or(OFF)?;
                if ways.is_changing() {
                    this.say("It waits until another change is over…", cx);
                }
                Ok(cx.background_executor().spawn(ways.change(confirmed)))
            });
            let ready = match turn {
                Ok(Ok(turn)) => turn.await,
                Ok(Err(why)) => Err(why),
                Err(_) => return,
            };
            // A tab that is closed by now sends nothing. What is sent goes on without it, and
            // what comes after that isn't sent.
            let (begins, mut begun) = mpsc::unbounded();
            let sent = this.update(cx, |_, cx| {
                let (tells, told) = oneshot::channel();
                let changing = ready?;
                let begins = move |at: usize| begins.unbounded_send(at).is_ok();
                let goes = async move { drop(tells.send(changing.goes(begins).await)) };
                cx.background_executor().spawn(goes).detach();
                Ok::<_, String>(told)
            });
            let words = match sent {
                Ok(Ok(told)) => {
                    while let Some(at) = begun.next().await {
                        let says =
                            format!("Applying {} ({} of {})…", names[at], at + 1, names.len());
                        if this.update(cx, |this, cx| this.say(says, cx)).is_err() {
                            return;
                        }
                    }
                    let became = told.await.map(|it| summed(Act::Apply, &it, &context));
                    became.map_or(NOT_SAID.into(), |(line, others)| {
                        [vec![line], others].concat().join("\n")
                    })
                }
                Ok(Err(why)) => why,
                Err(_) => return,
            };
            here::update(&this, cx, |this, window, cx| {
                this.changing = None;
                this.back(window, cx);
                this.say(words, cx);
            });
        }));
    }

    /// The text again, in place of the difference.
    fn back(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let had_focus = self.focus.is_focused(window);
        if self.tried.take().is_some() && had_focus {
            window.focus(&self.pane.focus_handle(cx), cx);
        }
        cx.notify();
    }

    // How it looks.

    fn bar(&self, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let (binding, context) = self.bound(cx).filter(|_| self.is != Is::Other)?;
        let is_production = context.as_ref().is_some_and(Context::is_as_production);
        let mark =
            is_production.then(|| div().flex_none().text_color(failed()).child("PRODUCTION"));
        let goes = div().flex_none().text_color(theme.text2);
        let goes = goes.child(format!("{} · {}", binding.context, binding.namespace));
        let button = |label: &'static str, is_main: bool| {
            push(label, is_main, theme).debug_selector(move || format!("manifest {label}"))
        };
        let why = match &context {
            _ if self.is == Is::Kustomization => Some(KUSTOMIZED),
            Some(it) if !it.is_writable() => Some(READ_ONLY),
            Some(_) => None,
            None => Some("There is no context of that name in your kubeconfigs."),
        };
        let says = match (&self.tried, why) {
            (_, Some(why)) => why.to_owned(),
            (Some(it), _) if it.changes() == 0 => "The server would change nothing".into(),
            (Some(it), _) => {
                format!("{} of {} change · not applied yet", it.changes(), it.trials.len())
            }
            _ => String::new(),
        };
        let says = div().flex_1().min_w_0().when(why.is_none(), |it| it.truncate()).child(says);
        let row = bar(theme).children(mark).child(goes).child(says);
        if why.is_some() {
            return Some(row.into_any_element());
        }
        let turns = match &self.tried {
            Some(_) => button("Back to the Text", false)
                .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            None => button("Diff", false)
                .on_click(cx.listener(|this, _, window, cx| this.tries(false, window, cx))),
        };
        let applies = button("Apply…", true)
            .on_click(cx.listener(|this, _, window, cx| this.tries(true, window, cx)));
        Some(row.child(turns).child(applies).into_any_element())
    }

    fn difference(&self, shown: &Shown) -> AnyElement {
        if shown.changes() == 0 && shown.words().is_empty() {
            return alone(NOTHING, &self.theme).into_any_element();
        }
        let (rows, theme) = (shown.rows.clone(), self.theme);
        let draw = move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
            let row = |at: usize| match &rows[at] {
                Row::Object(it) => text::row().text_color(theme.accent).child(it.clone()),
                Row::Line(it) => history::line(it, &theme),
            };
            range.map(row).collect::<Vec<_>>()
        };
        uniform_list("the file's difference", shown.rows.len(), draw)
            .with_width_from_item(Some(shown.widest))
            .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(&shown.scroll)
            .size_full()
            .into_any_element()
    }
}

impl Render for Manifest {
    fn render(&mut self, _: &mut Window, cx: &mut Cx<Self>) -> impl IntoElement {
        let bar = self.bar(cx);
        let is_there = bar.is_some();
        let theme = self.theme;
        let above = || div().flex_none().px(px(12.0)).py(px(6.0)).text_size(px(11.5));
        let said = self.says.clone().filter(|_| is_there);
        let said = said.map(|it| {
            let lines = it.lines().map(|it| div().child(it.to_owned())).collect::<Vec<_>>();
            above().text_color(theme.text2).children(lines)
        });
        let tried = self.tried.as_ref().filter(|_| is_there);
        let words = tried.map(Shown::words).filter(|it| !it.is_empty()).map(|words| {
            let one = |(is_wrong, words): (bool, String)| match is_wrong {
                true => wrong(words),
                false => div().text_color(theme.orange_text).child(words),
            };
            let all = above().id("what isn't applied").max_h(px(160.0)).overflow_y_scroll();
            all.children(words.into_iter().map(one))
        });
        let body = match tried {
            Some(shown) => div()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.back(window, cx);
                    }
                }))
                .size_full()
                .child(self.difference(shown))
                .into_any_element(),
            None => self.pane.clone().into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(is_there, |it| it.bg(theme.card).text_color(theme.text))
            .children(bar)
            .children(said)
            .children(words)
            .child(div().flex_1().min_h_0().child(body))
    }
}
