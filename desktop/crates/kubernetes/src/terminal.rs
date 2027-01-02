//! A terminal whose plain `kubectl` goes to one context ([`pin`]), whatever the person's
//! current one is, and a pod's container entered in one ([`Inside`]). What is typed there is
//! theirs: nothing here reaches into it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{App, Context as Cx, Entity, EntityId, Task, Window};
use overterm_command_line::quote::quoted;
use overterm_kube::change::{NO_NAMESPACE, READ_ONLY, Wish, is_namespace, spoken};
use overterm_kube::inside::{Entry, Inside, is_image};
use overterm_kube::pin::{self, Pin};
use overterm_kube::{Context, Unread};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::discovery::{Served, Verb};
use overterm_layout::SavedPin;
use overterm_window::{Confirmation, Corner, Word, WordIs};

use crate::changing::{BUSY, OFF, ONE, WRITTEN, in_context, namespace};
use crate::clusters::Clusters;
use crate::page::{Over, Page, Prompt};
use crate::panel::{Does, Typed};
use crate::picker::Picker;

const NO_POD: &str = "Only a pod has a terminal of its own: open one of its pods.";
const NO_DEPLOYMENT: &str = "Only a Deployment is rolled back.";
const NO_NODE: &str = "Only a node is drained: choose one under Nodes.";
const NO_DEBUG: &str = "This cluster's pods take no debug container.";
const NO_IMAGE: &str = "That names no image: name[:tag][@digest].";
const MOVED: &str = "Nothing was opened: the page went elsewhere while it was checked.";

/// What is known of the terminals of a context, for as long as the app runs.
#[derive(Default)]
pub struct Pinned {
    of: HashMap<EntityId, Held>,
    /// The pods that a person said yes to on production: each is asked about once, and a
    /// context's logs once for all of its pods.
    entered: Vec<(Context, Place, Inside)>,
}

/// Where one goes, and whether it does.
struct Held {
    pin: SavedPin,
    stands: Stands,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Stands {
    Goes,
    /// It went there before the app was started again, and isn't told yet.
    Comes,
    Lost(Lost),
}

/// Why a terminal doesn't go where it went the last time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub why: String,
    /// Its shell was told of a file with nothing in it, so that `kubectl` reaches no cluster.
    /// Not so where it couldn't be told anything.
    pub is_nowhere: bool,
}

impl Pinned {
    fn has_entered(&self, entry: &Entry) -> bool {
        self.has_been_in(&entry.context, &entry.place, entry.inside)
    }

    pub fn has_been_in(&self, of: &Context, at: &Place, how: Inside) -> bool {
        self.entered.iter().any(|(context, place, inside)| {
            context.name == of.name
                && context.is_same_way(of)
                && *inside == how
                && (how == Inside::Log || place == at)
        })
    }

    /// The person said yes to it.
    pub fn was_in(&mut self, entry: &Entry) {
        self.entered.push((entry.context.clone(), entry.place.clone(), entry.inside));
    }
}

impl Clusters {
    /// `terminal` goes there from now on.
    pub fn pins<T: 'static>(&mut self, terminal: &Entity<T>, pin: SavedPin, cx: &mut Cx<Self>) {
        self.holds(terminal, pin, Stands::Goes, cx);
    }

    /// It went there when it was open the last time. Until [`settles`](Self::settles) its
    /// bar says that it doesn't yet.
    pub fn comes_back<T: 'static>(
        &mut self,
        terminal: &Entity<T>,
        pin: SavedPin,
        cx: &mut Cx<Self>,
    ) {
        self.holds(terminal, pin, Stands::Comes, cx);
    }

    fn holds<T: 'static>(
        &mut self,
        terminal: &Entity<T>,
        pin: SavedPin,
        stands: Stands,
        cx: &mut Cx<Self>,
    ) {
        let id = terminal.entity_id();
        self.terminals.of.insert(id, Held { pin, stands });
        let gone = move |this: &mut Self, _: &mut T, _: &mut Cx<Self>| {
            this.terminals.of.remove(&id);
        };
        cx.observe_release(terminal, gone).detach();
    }

    /// Writes the file for one that comes back: its new `KUBECONFIG`, or why it has none. By
    /// the kubeconfigs and the marks as they are now, and never for another cluster or user
    /// than it had, whatever the context is called.
    pub fn pins_again(
        &mut self,
        terminal: EntityId,
        cx: &mut Cx<Self>,
    ) -> Task<Result<String, String>> {
        let Some(saved) = self.terminals.of.get(&terminal).map(|it| it.pin.clone()) else {
            return Task::ready(Err("it isn’t known any more.".into()));
        };
        let read = self.read_through(cx);
        let platform = self.platform().clone();
        cx.spawn(async move |this, cx| {
            let is_read = read.await;
            let found = this.read_with(cx, |it, _| {
                if !it.options().is_on {
                    return Err("Kubernetes is turned off in Settings.".to_owned());
                }
                if !is_read {
                    return Err(WRITTEN.into());
                }
                if let Some(why) = hidden(&saved, &it.unread) {
                    return Err(why);
                }
                let context = it.contexts.get(&saved.context);
                context
                    .ok_or_else(|| gone(&it.unread))
                    .and_then(|it| other(it, &saved).map_or_else(|| Ok(it.clone()), Err))
            });
            let context = found.map_err(|_| "Overterm is quitting.".to_owned())??;
            let namespace = saved.namespace.clone();
            let now = pin_to(&context, namespace.as_deref());
            let written = cx
                .background_executor()
                .spawn(async move { pin::write(&platform, &context, namespace.as_deref()) });
            let value = value_of(written.await)?.0;
            let _ = this.update(cx, |it, _| {
                if let Some(held) = it.terminals.of.get_mut(&terminal) {
                    held.pin = now;
                }
            });
            Ok(value)
        })
    }

    /// Its shell was told, or won't be.
    pub fn settles(&mut self, terminal: EntityId, end: Result<(), Lost>, cx: &mut Cx<Self>) {
        if let Some(held) = self.terminals.of.get_mut(&terminal) {
            held.stands = end.map_or_else(Stands::Lost, |()| Stands::Goes);
            cx.notify();
        }
    }

    /// Where it goes, for the next time. One that was lost is tried again then.
    pub fn pin_of(&self, terminal: EntityId) -> Option<SavedPin> {
        self.terminals.of.get(&terminal).map(|it| it.pin.clone())
    }

    pub(crate) fn is_pinned(&self, terminal: EntityId) -> bool {
        self.terminals.of.contains_key(&terminal)
    }

    /// The context that a terminal goes to, if that is marked as production now.
    pub fn production_of(&self, terminal: EntityId) -> Option<String> {
        let held = self.terminals.of.get(&terminal).filter(|it| it.stands == Stands::Goes)?;
        let context = self.contexts.get(&held.pin.context)?;
        context.is_as_production().then(|| context.name.clone())
    }

    /// Whether what is typed in a terminal by itself is left for the person's Return: it goes
    /// to a context marked as production, or its pin couldn't be made again. None while a pin
    /// that comes back isn't told yet; a terminal with no pin is Some(false).
    pub fn holds_return(&self, terminal: EntityId) -> Option<bool> {
        match self.terminals.of.get(&terminal).map(|it| &it.stands) {
            None => Some(false),
            Some(Stands::Comes) => None,
            Some(Stands::Lost(_)) => Some(true),
            Some(Stands::Goes) => Some(self.production_of(terminal).is_some()),
        }
    }

    /// A terminal's pin whose header says production now, by the name it shows: the first
    /// the Start card's T2 hears of.
    pub fn pinned_production(&self) -> Option<String> {
        let goes = self.terminals.of.values().filter(|it| it.stands == Stands::Goes);
        let mut found: Vec<String> = goes
            .filter_map(|held| self.contexts.get(&held.pin.context))
            .filter(|it| it.is_as_production())
            .map(|it| it.title().to_owned())
            .collect();
        found.sort();
        found.into_iter().next()
    }

    /// What the bar of a terminal says of where its `kubectl` goes, by the marks as they are
    /// now.
    pub fn word_of(&self, terminal: EntityId) -> Option<Word> {
        let Held { pin, stands } = self.terminals.of.get(&terminal)?;
        let name = &pin.context;
        let said = Some(&pin.display_name).filter(|it| !it.is_empty()).unwrap_or(name);
        match stands {
            Stands::Goes => {}
            Stands::Comes => {
                return Some(Word {
                    word: format!("{said} · not yet").into(),
                    says: format!(
                        "This terminal went to {name}. It isn’t told yet, and until then a plain \
                         kubectl in it reaches no cluster."
                    )
                    .into(),
                    is: WordIs::Quiet,
                });
            }
            Stands::Lost(Lost { why, is_nowhere }) => {
                let goes = if *is_nowhere {
                    "A plain kubectl in it reaches no cluster."
                } else {
                    "Its shell couldn’t be told: look where kubectl goes before you use it."
                };
                return Some(Word {
                    word: format!("{said} — pin lost").into(),
                    says: format!(
                        "This terminal went to {name}, and doesn’t any more: {why} {goes} Open a \
                         new one from the Kubernetes page."
                    )
                    .into(),
                    is: WordIs::Warns,
                });
            }
        }
        let context = self.contexts.get(name);
        let is_production = context.is_some_and(Context::is_as_production);
        let title = context.map_or(&**name, Context::title);
        let goes = format!("A plain kubectl in this terminal goes to {name}");
        let (word, says) = if is_production {
            (format!("{title} · PRODUCTION"), format!("{goes}, which is production."))
        } else {
            (title.to_owned(), format!("{goes}."))
        };
        let is = if is_production { WordIs::Warns } else { WordIs::Quiet };
        Some(Word { word: word.into(), says: says.into(), is })
    }
}

impl Page {
    /// Opens one in `context`; where that is marked as production, once the person said yes.
    pub fn ask_for_terminal(&mut self, context: &str, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(found) = self.clusters.read(cx).contexts.get(context).cloned() else {
            return self.not_opened(format!("There is no context “{context}”."), window, cx);
        };
        // Where one looks at one namespace of it, that is the one that is meant.
        let shown = self.looks.as_ref().filter(|it| it.context.name == context);
        let alone = shown.and_then(|_| self.namespace_alone());
        let namespace = alone.or_else(|| found.opens_in().map(ToOwned::to_owned));
        if !found.is_as_production() {
            return self.open_terminal(found, namespace, None, window, cx);
        }
        let place = namespace.as_ref().map(|it| format!(", namespace {it}")).unwrap_or_default();
        let goes = format!(
            "A plain kubectl, helm or k9s in the new tab goes to {context}{place} — with your own \
             credentials and rights. Nothing Overterm checks reaches into a terminal."
        );
        let at = namespace.as_ref().map_or("no namespace".into(), |it| format!("namespace {it}"));
        let asks = Confirmation {
            title: "Open a terminal pinned to production?".into(),
            lines: vec![goes.into(), "Your current context stays as it is.".into()],
            button: format!("Open Terminal in {}", found.title()).into(),
            ..in_context(&found, &at)
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            if yes {
                let _ =
                    page.update(cx, |it, cx| it.open_terminal(found, namespace, None, window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    // Into a pod.

    /// Why nobody goes into those, as far as it is known without asking.
    pub fn why_not_inside(&self, inside: Inside, places: &[Place], cx: &App) -> Option<String> {
        let looks = self.looks.as_ref()?;
        match places {
            [] => return Some("Nothing is selected.".into()),
            [one] if inside == Inside::Drain => match one.is("", "nodes") {
                true => {}
                false => return Some(NO_NODE.into()),
            },
            [one] if matches!(inside, Inside::RollBack(_)) => match one.is("apps", "deployments") {
                true => {}
                false => return Some(NO_DEPLOYMENT.into()),
            },
            [one] if one.is_pod() => {}
            [_] => return Some(NO_POD.into()),
            _ => return Some(ONE.into()),
        }
        if let Some(why) = inside.refused(&looks.context) {
            return Some(why.into());
        }
        let takes = |it: &Served| it.subresource("ephemeralcontainers").has(Verb::Patch);
        if inside == Inside::Debug && !self.served(&places[0]).is_some_and(takes) {
            return Some(NO_DEBUG.into());
        }
        let ways = self.clusters.read(cx).ways()?;
        ways.refused_inside(&looks.context, inside, &places[0])
    }

    /// `e`, `A`, `t` and `E`: into the open pod, or the one that is selected; `D`: of a node.
    pub fn enter_chosen(&mut self, inside: Inside, window: &mut Window, cx: &mut Cx<Self>) {
        match self.target(cx) {
            Ok(places) => self.enter_these(inside, places, window, cx),
            Err(why) => self.say(why, cx),
        }
    }

    pub fn enter_these(
        &mut self,
        inside: Inside,
        mut places: Vec<Place>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let why = match self.changing {
            Some(_) => Some(BUSY.to_owned()),
            None => self.why_not_inside(inside, &places, cx),
        };
        if let Some(why) = why {
            return self.say(why, cx);
        }
        let Some(place) = places.pop() else { return };
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return self.say(OFF, cx) };
        let asks = cx.background_executor().spawn(ways.enters(&looks.context, inside, &place));
        self.say(format!("Checking… {}", spoken(&place)), cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let entry = asks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                cx.notify();
                match entry {
                    Ok(entry) => this.entered(entry, window, cx),
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }

    /// Whether the page is still where `entry` was asked for, with nothing over it.
    fn is_at(&self, entry: &Entry) -> bool {
        self.is_shown
            && self.over.is_none()
            && self.looks.as_ref().is_some_and(|it| it.context.name == entry.context.name)
    }

    /// Of several containers the person says which.
    fn entered(&mut self, entry: Entry, window: &mut Window, cx: &mut Cx<Self>) {
        if !self.is_at(&entry) {
            return self.say(MOVED, cx);
        }
        if entry.containers.len() < 2 {
            let container = entry.containers.first().cloned();
            return self.enter_container(entry, container, window, cx);
        }
        let picker = Picker::containers(entry);
        let (field, _hears) = self.asks("Which container?", window, cx);
        self.over = Some(Over::Picker { picker, field, _hears });
        cx.notify();
    }

    /// The image of a debug container, with what the settings say to begin with.
    fn asks_image(
        &mut self,
        entry: Entry,
        container: Option<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if !self.is_at(&entry) {
            return self.say(MOVED, cx);
        }
        let own = entry.context.settings.debug_image.clone();
        let image = own.unwrap_or_else(|| self.clusters.read(cx).options().debug_image.clone());
        let (field, _hears) = self.asks("Image", window, cx);
        field.update(cx, |it, cx| {
            it.set_text(&image, cx);
            it.select_all(cx);
        });
        let asks = Prompt::Image(Box::new(entry), container);
        self.over = Some(Over::Asks { asks, field, why: None, _hears });
        cx.notify();
    }

    /// What was asked for is typed.
    pub fn answered(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(Over::Asks { asks, field, why, .. }) = &mut self.over else { return };
        let typed = field.read(cx).text().trim().to_owned();
        match asks {
            Prompt::Image(..) if !is_image(&typed) => {
                *why = Some(NO_IMAGE.into());
                cx.notify();
            }
            Prompt::Folder => {
                let not = self.typed_folder(&typed, window, cx);
                if let Some(Over::Asks { why, .. }) = &mut self.over {
                    *why = not.map(ToOwned::to_owned);
                    cx.notify();
                }
            }
            Prompt::Filter(filter) => {
                let filter = std::mem::take(filter);
                if self.save_filter(&typed, &filter, cx) {
                    self.close_over(window, cx);
                } else if let Some(Over::Asks { asks, why, .. }) = &mut self.over {
                    (*asks, *why) = (Prompt::Filter(filter), Some("It needs a name.".into()));
                    cx.notify();
                }
            }
            Prompt::Snippet(fills) => {
                let mut fills = (**fills).clone();
                fills.takes(typed);
                self.close_over(window, cx);
                self.fills(fills, window, cx);
            }
            Prompt::Namespace => match is_namespace(&typed) {
                true => {
                    self.close_over(window, cx);
                    self.wants_of(Wish::Create, vec![namespace(&typed)], window, cx);
                }
                false => {
                    *why = Some(NO_NAMESPACE.into());
                    cx.notify();
                }
            },
            Prompt::Image(entry, container) => {
                let entry = Entry { image: Some(typed), ..(**entry).clone() };
                let container = container.clone();
                self.close_over(window, cx);
                self.enter_container(entry, container, window, cx);
            }
        }
    }

    /// On production it is asked first, once a pod for as long as the app runs; what changes
    /// something, everywhere and each time.
    pub fn enter_container(
        &mut self,
        mut entry: Entry,
        container: Option<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if entry.inside == Inside::Debug && entry.image.is_none() {
            return self.asks_image(entry, container, window, cx);
        }
        if let Inside::RollBack(to) = entry.inside {
            entry.image = self.images_of(&entry.place, to);
        }
        let is_free = !entry.context.is_as_production()
            || self.clusters.read(cx).terminals.has_entered(&entry);
        if is_free && !entry.inside.writes() {
            return self.open_inside(entry, container, window, cx);
        }
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !self.is_at(&entry) || stands.unwrap_or(true) {
            return self.say(MOVED, cx);
        }
        let asks = question(&entry, container.as_deref());
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| {
                if !yes {
                    return it.say("Nothing was opened.", cx);
                }
                if !entry.inside.writes() {
                    it.clusters.update(cx, |it, _| it.terminals.was_in(&entry));
                }
                it.open_inside(entry, container, window, cx);
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn open_inside(
        &mut self,
        entry: Entry,
        container: Option<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let words = entry.words(container.as_deref());
        let Entry { context, place, inside, .. } = entry;
        self.open_terminal(
            context,
            place.namespace,
            Some((Some(inside), Does::Kubectl(words))),
            window,
            cx,
        );
    }

    /// `asked`: the context as it was when the person wanted it. Another that has its name by
    /// now isn't what they said yes to. `goes`: what runs in it at once.
    pub fn open_terminal(
        &mut self,
        asked: Context,
        namespace: Option<String>,
        goes: Option<(Option<Inside>, Does)>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let read = self.clusters.update(cx, |it, cx| it.read_now(cx));
        let clusters = self.clusters.clone();
        let platform = clusters.read(cx).platform().clone();
        let front = self.window.read_with(cx, |it, _| it.directory().map(Path::to_owned));
        let front = front.ok().flatten();
        let written = cx.spawn(async move |_, cx| {
            if !read.await {
                return Err(WRITTEN.into());
            }
            let context = clusters.read_with(cx, |it, _| it.contexts.as_asked(&asked).cloned());
            let context = context.ok_or_else(|| {
                format!("{} Or it is marked as another. Pick it again.", asked.moved())
            })?;
            // The setting may have come meanwhile.
            if let Some(why) = goes.as_ref().and_then(|it| it.0?.refused(&context)) {
                return Err(why.into());
            }
            let is_change = matches!(goes, Some((_, Does::Program(_))));
            if is_change && !context.is_writable() {
                return Err(READ_ONLY.into());
            }
            let to = Box::new(pin_to(&context, namespace.as_deref()));
            let bound: Vec<PathBuf> = clusters
                .read_with(cx, |it, _| it.bindings.on(&context.name).map(PathBuf::from).collect());
            let written = cx.background_executor().spawn(async move {
                let pin = pin::write(&platform, &context, namespace.as_deref())?;
                let folder = pin.folder.or_else(|| checkout_of(bound, front.as_deref()));
                Ok(Pin { folder, ..pin })
            });
            let (value, folder) = value_of(written.await)?;
            let does = goes.map(|it| it.1);
            Ok::<_, String>(Typed::Kubeconfig { value, folder, pin: to, does })
        });
        let (types, workspace) = (self.types.clone(), self.window.clone());
        cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |this, window, cx| match written {
                // The tab that comes puts the page away: not while it is at work.
                Ok(typed) => window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| types(it, typed, window, cx));
                }),
                Err(why) => this.not_opened(why, window, cx),
            });
        })
        .detach();
    }

    /// The page may not be on screen.
    fn not_opened(&self, words: String, window: &mut Window, cx: &mut Cx<Self>) {
        let corner = Corner { title: "Terminal".into(), words: words.into(), open: None };
        let _ = self.window.clone().update(cx, |it, cx| {
            it.show_corner(corner, |_, _, _| (), window, cx);
        });
    }
}

/// The checkout that a terminal of its context opens in: that of the tab in front, else the
/// first that is there. Blocks.
fn checkout_of(bound: Vec<PathBuf>, front: Option<&Path>) -> Option<PathBuf> {
    // A binding has its real path.
    let front = front.and_then(|it| it.canonicalize().ok());
    let is_around = |it: &&PathBuf| front.as_ref().is_some_and(|front| front.starts_with(it));
    let own = bound.iter().filter(is_around).max_by_key(|it| it.components().count()).cloned();
    own.into_iter().chain(bound).find(|it| it.is_dir())
}

/// The `KUBECONFIG` that was written, as a text, and the folder that it opens in.
fn value_of(written: std::io::Result<Pin>) -> Result<(String, Option<PathBuf>), String> {
    let not = |why: String| format!("Its kubeconfig wasn’t written: {why}");
    let Pin { kubeconfig, folder } = written.map_err(|it| not(it.to_string()))?;
    let value = kubeconfig.into_string();
    Ok((value.map_err(|_| not("a kubeconfig's path isn't a text".into()))?, folder))
}

pub fn pin_to(context: &Context, namespace: Option<&str>) -> SavedPin {
    SavedPin {
        context: context.name.clone(),
        cluster: context.cluster.clone(),
        user: context.user.clone(),
        namespace: namespace.map(ToOwned::to_owned),
        display_name: context.title().to_owned(),
        is_production: context.is_as_production(),
        kubeconfigs: context.files().map(|it| it.to_string_lossy().into_owned()).collect(),
        way: Some(context.way()),
    }
}

/// Why there is no context of that name.
fn gone(unread: &[Unread]) -> String {
    match unread {
        [] => "No kubeconfig names that context any more.".into(),
        _ => "No kubeconfig that can be read names that context.".into(),
    }
}

/// Why nobody can say what its context is now. With no more than the names of a cluster and a
/// user, the next file's of these names would pass for them while its own can't be read.
fn hidden(then: &SavedPin, unread: &[Unread]) -> Option<String> {
    if then.way.is_some() {
        return None;
    }
    let is_unread = |file: &&String| unread.iter().any(|it| it.file == Path::new(file));
    let file = then.kubeconfigs.iter().find(is_unread)?;
    Some(format!("{file} can't be read now, and what {} is may stand there.", then.context))
}

/// Why it isn't the one that was meant, though it has its name.
fn other(now: &Context, then: &SavedPin) -> Option<String> {
    let is_same = match &then.way {
        Some(way) => *way == now.way(),
        // The Swift app has no more than their names.
        None => (&now.cluster, &now.user) == (&then.cluster, &then.user),
    };
    let why = "That context is another cluster or user by now, or is in another file.";
    (!is_same).then(|| why.into())
}

impl Prompt {
    pub fn title(&self) -> String {
        match self {
            Self::Image(entry, _) => format!("Debug {}", spoken(&entry.place)),
            Self::Namespace => "New Namespace".into(),
            Self::Folder => "Go to Folder".into(),
            Self::Filter(_) => "Save This Filter".into(),
            Self::Snippet(fills) => format!("Run “{}”", fills.name),
        }
    }

    pub fn says(&self) -> String {
        match self {
            Self::Image(_, Some(container)) => {
                format!("The image of a container that sees {container}'s processes")
            }
            Self::Image(_, None) => "The image of a container that joins the pod".into(),
            Self::Namespace => "Its name".into(),
            Self::Folder => "A path in the container".into(),
            Self::Snippet(fills) => format!("Its {}, as it is typed", fills.wanted()),
            Self::Filter(filter) => format!("A name for {filter}, with its list and namespaces"),
        }
    }
}

/// What changes something is asked with the line that does it.
fn question_of_change(entry: &Entry, container: Option<&str>) -> Confirmation {
    let Entry { context, place, image, note, .. } = entry;
    let words: Vec<_> = entry.words(container).iter().map(|it| quoted(it)).collect();
    let ends =
        format!("Runs in a new tab pinned to {}: kubectl {}", context.title(), words.join(" "));
    let at = place.namespace.as_ref().map_or("cluster-wide".into(), |it| format!("namespace {it}"));
    let asks = |title: String, does: String, button: &'static str| Confirmation {
        title: title.into(),
        lines: [does, ends].into_iter().chain(note.clone()).map(Into::into).collect(),
        typed: context.is_as_production().then(|| place.name.clone().into()),
        button: button.into(),
        is_destructive: entry.inside == Inside::Drain,
        ..in_context(context, &at)
    };
    if entry.inside == Inside::Drain {
        let does = "It is cordoned, then its pods are evicted — DaemonSets' stay — each only as \
                    its PodDisruptionBudgets allow: the tab shows what is evicted and what blocks \
                    it. Uncordon it after.";
        return asks(format!("Drain {}?", spoken(place)), does.into(), "Drain in a Tab");
    }
    if let Inside::RollBack(to) = entry.inside {
        let has = image.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
        let does = format!(
            "Its pods are replaced by those of revision {to}{has}, as its strategy has it. What \
             it is now stays in its history."
        );
        let title = format!("Roll back {} to revision {to}?", spoken(place));
        return asks(title, does, "Roll Back in a Tab");
    }
    let sees = container.map(|it| format!(", seeing container {it}'s processes"));
    let does = format!(
        "An ephemeral container running {} joins the pod{}, and the tab attaches to it. It stays \
         in the pod's spec until the pod goes: it can't be removed.",
        image.as_deref().unwrap_or_default(),
        sees.unwrap_or_default()
    );
    asks(format!("Add a debug container to {}?", spoken(place)), does, "Debug in a Tab")
}

fn question(entry: &Entry, container: Option<&str>) -> Confirmation {
    if entry.inside.writes() {
        return question_of_change(entry, container);
    }
    let Entry { context, place, note, .. } = entry;
    let (name, title) = (&context.name, context.title());
    let namespace = place.namespace.as_deref().unwrap_or_default();
    let of = container.map(|it| format!(", container {it}")).unwrap_or_default();
    let (asks, does, button) = match entry.inside {
        Inside::Shell => (
            "Open a shell in a production pod?",
            "open a shell in",
            format!("Open Shell in {title}"),
        ),
        Inside::Attach => {
            ("Attach to a production pod?", "attach to", format!("Attach in {title}"))
        }
        _ => (
            "Follow a production pod's log in a tab?",
            "follow the log of",
            format!("Follow in {title}"),
        ),
    };
    let goes = match entry.inside {
        Inside::Shell => {
            "Inside the container it can do anything the container can, with your own credentials."
        }
        Inside::Attach => {
            "What you type goes to the container's own program, and an interrupt may end it."
        }
        _ => "It only reads. Once it ends, or is interrupted, the tab is a plain shell there.",
    };
    let once = match entry.inside {
        Inside::Log => "This is asked once a context for as long as Overterm runs.",
        _ => "This is asked once a pod for as long as Overterm runs.",
    };
    let mut lines = vec![
        format!("You are about to {does} pod {namespace}/{}{of}. {goes}", place.name),
        format!("The tab is pinned to {name}: a plain kubectl there goes to production."),
        once.into(),
    ];
    lines.extend(note.clone());
    Confirmation {
        title: asks.into(),
        lines: lines.into_iter().map(Into::into).collect(),
        button: button.into(),
        ..in_context(context, &format!("namespace {namespace}"))
    }
}
