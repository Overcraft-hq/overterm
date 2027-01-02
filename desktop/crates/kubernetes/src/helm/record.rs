//! What is in a revision's record: its values, its manifest and its notes, or what is new in
//! it. A record is a Secret, so each is asked for by a press and by nothing else.
//!
//! - It comes masked out of `kube-detail`, off the interface's thread. The record itself is
//!   gone by then.
//! - It is in memory for as long as its release is open on a page that shows. Another
//!   release, another scope or context, Escape and a page that goes let go of it; and
//!   nothing asks for it again by itself.
//! - On a context marked as production the person is asked first, once until the app ends.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, SharedString, Task, UniformListScrollHandle, Window, div, prelude::*,
    px,
};
use overterm_kube::{Answer, Unanswered};
use overterm_kube_detail::helm::Record;
use overterm_kube_detail::helm::opened::{self, Opened};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_window::{Confirmation, push};

use super::{Helm, Key};
use crate::compare::Compared;
use crate::detail::text::{self, Text};
use crate::detail::view::{alone, bar};
use crate::page::{Over, Page};

const HIDDEN: &str = "Hidden again when the page was hidden.";
const COMPARED: &str = "The person's values, then each object of the manifest. What looks secret \
                        is masked: (before) and (after) where it isn't the same any more.";

/// What of a release shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    /// By the labels alone.
    #[default]
    History,
    Values,
    Manifest,
    Notes,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::History, Self::Values, Self::Manifest, Self::Notes];

    pub fn title(self) -> &'static str {
        match self {
            Self::History => "History",
            Self::Values => "Values",
            Self::Manifest => "Manifest",
            Self::Notes => "Notes",
        }
    }
}

/// The one record that was read.
pub struct Reading {
    pub revision: u32,
    pub came: Came,
    drawn: Option<(Part, bool, Text)>,
    lines: UniformListScrollHandle,
    _reads: Task<()>,
}

pub enum Came {
    Reads,
    Here(Arc<Opened>),
    Failed(String),
    /// Let go of, for nobody looked.
    Hidden,
}

impl Reading {
    pub fn kinds(&self) -> &[(String, String)] {
        match &self.came {
            Came::Here(it) => &it.kinds,
            _ => &[],
        }
    }
}

impl Helm {
    /// The revision that its parts are of: the one that was picked, else the newest.
    pub fn picked(&self) -> Option<&Record> {
        let release = self.opened()?;
        let picked = release.history.iter().find(|it| Some(it.revision) == self.revision);
        Some(picked.unwrap_or(release.latest()))
    }

    /// Nothing of a record stays but that there was one.
    pub fn hides_record(&mut self) {
        if let Some(reading) = &mut self.reading {
            (reading.came, reading.drawn) = (Came::Hidden, None);
            reading._reads = Task::ready(());
        }
    }

    /// Another release, or none: the next begins with its history.
    pub fn lets_go(&mut self) {
        (self.reading, self.revision, self.part) = (None, None, Part::History);
    }

    /// The chart of the newest revision, once a person had that read.
    pub fn chart(&self, key: &Key, newest: u32) -> Option<&opened::Chart> {
        self.charts.iter().find(|it| it.0 == *key && it.1 == newest).map(|it| &it.2)
    }
}

/// The record in an answer, or why there is none. Never with a word out of the answer but
/// what the server says of a refusal.
fn body(
    answer: Result<Answer, Unanswered>,
    record: &Record,
    context: &str,
) -> Result<Vec<u8>, String> {
    let answer = answer.map_err(|why| why.said(context))?;
    match answer.code {
        200..300 => Ok(answer.body),
        404 => Err(format!("Revision {} isn't there any more.", record.revision)),
        code => {
            let why = Status::of_answer(code, answer.retry_after.as_deref(), &answer.body);
            Err(format!("Revision {} couldn't be read: {}", record.revision, why.message))
        }
    }
}

impl Page {
    pub fn show_part(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        let Some(helm) = self.looks.as_mut().map(|it| &mut it.helm) else { return };
        helm.part = part;
        cx.notify();
        if part != Part::History {
            self.read_record(window, cx);
        }
    }

    pub fn pick_revision(&mut self, revision: u32, cx: &mut Context<Self>) {
        let Some(helm) = self.looks.as_mut().map(|it| &mut it.helm) else { return };
        helm.revision = Some(revision);
        cx.notify();
    }

    /// Reads the picked revision's record, unless it is here.
    fn read_record(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(looks) = &self.looks else { return };
        let Some(record) = looks.helm.picked().cloned() else { return };
        let has = looks.helm.reading.as_ref().filter(|it| it.revision == record.revision);
        if has.is_some_and(|it| matches!(it.came, Came::Reads | Came::Here(_))) {
            return;
        }
        self.once_asked(window, cx, move |this, cx| this.asks_record(record, cx));
    }

    /// Does it, after a yes where the context is production and nobody was asked yet.
    fn once_asked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let says = "A release is a Secret of Helm's: reading it reads its values and manifest. \
                    Overterm masks what looks secret, keeps it only while it shows, and never \
                    writes or logs it.";
        let asks = |title: &str| Confirmation {
            title: format!("Read a release on {title}?").into(),
            scope: Some(title.to_owned().into()),
            is_grave: true,
            lines: vec![
                says.into(),
                "Asked once per production context until the app ends.".into(),
            ],
            button: "Read Release".into(),
            ..Confirmation::default()
        };
        self.once_asked_by(asks, window, cx, |this, _, cx| does(this, cx));
    }

    /// The same, in other words.
    pub fn once_asked_by(
        &mut self,
        asks: impl FnOnce(&str) -> Confirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(looks) = &self.looks else { return };
        let (name, title) = (looks.context.name.clone(), looks.context.title().to_owned());
        let is_agreed = self.clusters.read(cx).reads_releases.contains(&name);
        if !looks.context.is_production() || is_agreed {
            return does(self, window, cx);
        }
        let asks = asks(&title);
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            let _ = page.update(cx, |this, cx| {
                if !yes {
                    if let Some(looks) = &mut this.looks {
                        looks.helm.part = Part::History;
                    }
                    return cx.notify();
                }
                this.clusters.update(cx, |it, _| it.reads_releases.insert(name.clone()));
                // It took its time: what was meant may be gone.
                if this.looks.as_ref().is_some_and(|it| it.context.name == name) {
                    does(this, window, cx);
                }
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn asks_record(&mut self, record: Record, cx: &mut Context<Self>) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        let Some(looks) = self.looks.as_mut().filter(|_| self.is_shown) else { return };
        if looks.helm.picked() != Some(&record) {
            return;
        }
        let context = looks.context.clone();
        let asked = ways.get_at_most(opened::LONGEST, &context, For::Asked, record.ask());
        let revision = record.revision;
        let reads = cx.background_executor().spawn(async move {
            let body = body(asked.await, &record, &context.name)?;
            opened::read(&body, record.storage).map_err(|why| why.to_string())
        });
        let _reads = cx.spawn(async move |this, cx| {
            let came = reads.await;
            let _ = this.update(cx, |this, cx| {
                let Some(helm) = this.looks.as_mut().map(|it| &mut it.helm) else { return };
                if let Ok(it) = &came {
                    helm.learn_chart(it);
                }
                let Some(reading) = &mut helm.reading else { return };
                reading.came = match came {
                    Ok(it) => Came::Here(Arc::new(it)),
                    Err(why) => Came::Failed(why),
                };
                cx.notify();
            });
        });
        let lines = UniformListScrollHandle::new();
        let came = Came::Reads;
        looks.helm.reading = Some(Reading { revision, came, drawn: None, lines, _reads });
        cx.notify();
    }

    /// The one before `revision` that is kept, against it.
    pub fn compare_with_previous(
        &mut self,
        revision: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(release) = self.looks.as_ref().and_then(|it| it.helm.opened()) else { return };
        let mut from = release.history.iter().skip_while(|it| it.revision != revision);
        let Some(new) = from.next().cloned() else { return };
        self.compare_records(from.next().cloned(), new, window, cx);
    }

    /// `revision` and the one that is picked, the older first.
    pub fn compare_with_picked(
        &mut self,
        revision: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(helm) = self.looks.as_ref().map(|it| &it.helm) else { return };
        let Some((release, picked)) = helm.opened().zip(helm.picked()) else { return };
        let Some(other) = release.history.iter().find(|it| it.revision == revision) else { return };
        let (old, new) =
            if other.revision < picked.revision { (other, picked) } else { (picked, other) };
        self.compare_records(Some(old.clone()), new.clone(), window, cx);
    }

    fn compare_records(
        &mut self,
        old: Option<Record>,
        new: Record,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.once_asked(window, cx, move |this, cx| {
            let Some(ways) = this.clusters.read(cx).ways().cloned() else { return };
            let Some(looks) = this.looks.as_ref().filter(|_| this.is_shown) else { return };
            let context = looks.context.clone();
            let from = old.as_ref().map_or("nothing".into(), |it| it.revision.to_string());
            let title = format!("Helm {}: revision {from} → {}", new.release, new.revision);
            let ask =
                |it: &Record| ways.get_at_most(opened::LONGEST, &context, For::Asked, it.ask());
            let first = old.as_ref().map(ask);
            let second = ask(&new);
            let reads = cx.background_executor().spawn(async move {
                let first = async {
                    match first {
                        Some(asked) => Some(asked.await),
                        None => None,
                    }
                };
                let (first, second) = futures::join!(first, second);
                let second = body(second, &new, &context.name)?;
                let first = first.zip(old.as_ref()).map(|(it, old)| body(it, old, &context.name));
                opened::compare(first.transpose()?.as_deref(), &second, new.storage)
                    .map_err(|why| why.to_string())
            });
            this.over = Some(Over::Compared(Compared::new(title, COMPARED, reads, cx)));
            cx.notify();
        });
    }

    /// The picked revision's values, manifest or notes.
    pub fn record_drawn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let again = |words: String, cx: &mut Context<Self>| {
            let press = push("Read Again", false, &theme)
                .debug_selector(|| "Read Again".into())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.read_record(window, cx);
                }));
            let words = div().px(px(16.0)).text_center().text_color(theme.text2).child(words);
            let all = div().size_full().flex().flex_col().items_center().justify_center();
            all.gap(px(8.0)).child(words).child(press).into_any_element()
        };
        let Some(helm) = self.looks.as_mut().map(|it| &mut it.helm) else {
            return div().into_any_element();
        };
        let (part, all, picked) = (helm.part, helm.shows_all, helm.picked().map(|it| it.revision));
        let reading = helm.reading.as_mut().filter(|it| Some(it.revision) == picked);
        // The question stands over the page, or another revision was picked.
        let Some(reading) = reading else {
            return again("This revision wasn't read yet.".into(), cx);
        };
        let it = match &reading.came {
            Came::Reads => {
                return alone("Reading the release's record…", &theme).into_any_element();
            }
            Came::Failed(why) => {
                let why = why.clone();
                return again(why, cx);
            }
            Came::Hidden => return again(HIDDEN.into(), cx),
            Came::Here(it) => it.clone(),
        };
        let (words, says, nothing) = said(&it, part, all);
        let is_drawn = reading.drawn.as_ref().is_some_and(|it| (it.0, it.1) == (part, all));
        if !is_drawn {
            reading.drawn = Some((part, all, Text::new(0, words)));
        }
        let lines = match &reading.drawn {
            Some((_, _, text)) if !words.is_empty() => text::yaml(text, &reading.lines, &theme),
            _ => alone(nothing, &theme).into_any_element(),
        };
        let copy = push("Copy", false, &theme).on_click(cx.listener(|this, _, _, cx| {
            let Some(helm) = this.looks.as_ref().map(|it| &it.helm) else { return };
            let Some(Came::Here(it)) = helm.reading.as_ref().map(|it| &it.came) else { return };
            this.copy(said(it, helm.part, helm.shows_all).0.to_owned(), cx);
            this.say("Copied, as it is masked here.", cx);
        }));
        let which = (part == Part::Values).then(|| {
            let words = if all { "Computed" } else { "User-supplied" };
            push(words, false, &theme).id("which values").on_click(cx.listener(|this, _, _, cx| {
                if let Some(looks) = &mut this.looks {
                    looks.helm.shows_all ^= true;
                }
                cx.notify();
            }))
        });
        let says = div().id("record says").flex_1().min_w_0().truncate().child(says.clone());
        let bar = bar(&theme).child(says).children(which).child(copy);
        let all = div().debug_selector(|| "record".into()).size_full().flex().flex_col();
        all.child(bar).child(div().flex_1().min_h_0().py(px(6.0)).child(lines)).into_any_element()
    }

    /// What its record says of the whole revision, over its history.
    pub fn record_summary(&self) -> Option<Div> {
        let helm = &self.looks.as_ref()?.helm;
        let Came::Here(it) = &helm.reading.as_ref()?.came else { return None };
        let small = || div().text_size(px(11.0)).text_color(self.theme.text2);
        let version = Some(&it.chart.app_version).filter(|it| !it.is_empty());
        let version = version.map(|it| format!(" · app {it}")).unwrap_or_default();
        let chart = format!("Revision {}: {}{version}", it.revision, it.chart);
        let lines = [chart, it.summary.clone()].into_iter().filter(|it| !it.is_empty());
        Some(div().pb(px(6.0)).children(lines.map(|it| small().child(it))))
    }
}

/// A part's text, what is said above it, and what where there is none.
fn said(it: &Opened, part: Part, all: bool) -> (&str, SharedString, &'static str) {
    let masked = |count: usize| match count {
        0 => "nothing in it looked secret".to_owned(),
        1 => "1 value masked".into(),
        count => format!("{count} values masked"),
    };
    let revision = it.revision;
    match part {
        Part::Values if all => {
            let says = format!("Revision {revision} · the chart's own with the person's over them");
            (&it.all_values, format!("{says} · {}", masked(it.all_masked)).into(), "No values.")
        }
        Part::Values => {
            let says = format!("Revision {revision} · what helm was given");
            let says = format!("{says} · {}", masked(it.masked)).into();
            (&it.values, says, "No values were given: the chart's own hold.")
        }
        Part::Manifest => {
            let mut says = format!("Revision {revision} · as Helm rendered it");
            if it.secrets > 0 {
                let what = if it.secrets == 1 { "Secret's data" } else { "Secrets' data" };
                says += &format!(" · {} {what} masked", it.secrets);
            }
            if it.left_out > 0 {
                says += &format!(" · {} left out", it.left_out);
            }
            (&it.manifest, says.into(), "The manifest is empty.")
        }
        Part::Notes | Part::History => {
            let says =
                format!("Revision {revision} · NOTES.txt as rendered, credentials taken out");
            (&it.notes, says.into(), "The chart has no notes.")
        }
    }
}

impl Helm {
    fn learn_chart(&mut self, it: &Opened) {
        let Some(release) = self.opened() else { return };
        if release.latest().revision != it.revision {
            return;
        }
        let key = Key::of(release);
        self.charts.retain(|it| it.0 != key);
        self.charts.push((key, it.revision, it.chart.clone()));
    }
}
